//! Rust-owned RGB lighting storage opening, legacy envelope/key migration, and side-effect
//! receipts executed by native preference adapters.

use std::sync::Arc;

use cutout_application::lighting::accessory::AccessoryRecord;
use cutout_core::{
    LightingBrightness, LightingPowerState, RgbColor, RgbLightingConfirmationState,
    RgbLightingProfileKind, RgbLightingRecordError, RgbLightingRequestedState,
};
use serde::Deserialize;
use uuid::Uuid;

use super::{MobileRgbLightingAccessoryStore, MobileRgbLightingRecordError};
use crate::{MobileRideDatabaseError, RideDatabaseHandle};

pub(super) const INVALID_IDENTIFIER_ERROR: &str = "Invalid lighting accessory identifier";

/// Identifier validation policy supplied by the platform adapter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRgbLightingIdentifierPolicy {
    /// `CoreBluetooth` identifiers must parse as UUIDs and are canonicalized uppercase.
    #[default]
    UuidOnly,
    /// Android and other platform-scoped opaque identifiers (for example MAC addresses).
    PlatformScoped,
}

/// Raw legacy single-accessory `lighting.restore.*` preference values.
///
/// Platforms read values directly from storage without validating ranges, UUID syntax, or
/// migration eligibility.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingLegacyRestoreKeys {
    /// Raw `lighting.restore.enabled` value when the key exists.
    pub enabled: Option<bool>,
    /// Raw `lighting.restore.platformIdentifier` value when the key exists.
    pub platform_identifier: Option<String>,
    /// Raw `lighting.restore.powerOn` value when the key exists.
    pub power_on: Option<bool>,
    /// Raw `lighting.restore.red` value when the key exists.
    pub red: Option<i64>,
    /// Raw `lighting.restore.green` value when the key exists.
    pub green: Option<i64>,
    /// Raw `lighting.restore.blue` value when the key exists.
    pub blue: Option<i64>,
    /// Raw `lighting.restore.brightness` value when the key exists.
    pub brightness: Option<i64>,
}

/// Raw platform storage read handed to Rust when opening lighting persistence.
///
/// A separate legacy `lighting.accessory.capabilitiesFingerprint` key is intentionally absent so
/// it can never bless a raw record that predates the atomic envelope.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingStorageSnapshot {
    /// Versioned collection bytes (`lighting.accessories.store` / Android `"store"`).
    pub store_bytes: Option<Vec<u8>>,
    /// Previous single-accessory envelope or raw record bytes (`lighting.accessory.record`).
    pub legacy_record_bytes: Option<Vec<u8>>,
    /// Legacy `lighting.restore.*` values, if the platform ever stored them.
    pub legacy_restore: Option<MobileRgbLightingLegacyRestoreKeys>,
    /// Platform identifier validation rule.
    pub identifier_policy: MobileRgbLightingIdentifierPolicy,
}

/// Side-effect receipt executed by the platform storage adapter after a Rust transition.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingStorageReceipt {
    /// Serialized versioned collection bytes to persist when state mutated.
    pub store_bytes_to_write: Option<Vec<u8>>,
    /// Remove `lighting.accessory.record` and `lighting.accessory.capabilitiesFingerprint`
    /// only after `store_bytes_to_write` (when present) has been written.
    pub remove_legacy_record_keys: bool,
    /// Remove `lighting.restore.*` keys only after `store_bytes_to_write` (when present) has
    /// been written.
    pub remove_legacy_restore_keys: bool,
}

/// Outcome of ensuring a persisted record for a verified connected accessory identity.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingEnsureReceipt {
    /// `true` only when a new record was created for the connected identity.
    pub created: bool,
    /// Platform storage writes and removals to execute.
    pub storage: MobileRgbLightingStorageReceipt,
    /// Error description when pairing or encoding failed.
    pub error_message: Option<String>,
}

/// Result of opening platform lighting storage through the single Rust owner.
#[derive(Debug, uniffi::Record)]
pub struct MobileRgbLightingOpenResult {
    /// Rust-owned store holding the selected vehicle, active record, and any load error.
    pub store: Arc<MobileRgbLightingAccessoryStore>,
    /// Platform storage writes and removals to execute.
    pub receipt: MobileRgbLightingStorageReceipt,
}

/// Result of reconciling SQLite lighting accessory storage with optional legacy preference bytes.
#[derive(Clone, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRgbLightingReconciledStoreDto {
    /// Authoritative store bytes loaded from SQLite, if a row exists.
    pub store_bytes: Option<Vec<u8>>,
    /// `true` when supplied legacy store bytes were processed and the platform may remove its
    /// legacy store key.
    pub clear_legacy: bool,
}

#[uniffi::export]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports owned boundary inputs"
)]
impl RideDatabaseHandle {
    /// Loads the durable RGB lighting accessory store bytes from SQLite, returning `None` when no
    /// row exists.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the store cannot be queried.
    pub fn rgb_lighting_accessory_store_bytes(
        &self,
    ) -> Result<Option<Vec<u8>>, MobileRideDatabaseError> {
        self.inner
            .rgb_lighting_accessory_store_bytes()
            .map_err(crate::map_ride_database_error)
    }

    /// Replaces the durable RGB lighting accessory store bytes in SQLite.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the bytes are invalid or cannot be committed.
    pub fn save_rgb_lighting_accessory_store_bytes(
        &self,
        bytes: Vec<u8>,
    ) -> Result<(), MobileRideDatabaseError> {
        self.inner
            .save_rgb_lighting_accessory_store_bytes(bytes)
            .map_err(crate::map_ride_database_error)
    }

    /// Performs a one-time legacy migration into SQLite. Writes only when no row exists yet and
    /// returns the authoritative stored bytes.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the bytes are invalid or the store cannot be
    /// queried or committed.
    pub fn import_legacy_rgb_lighting_accessory_store_bytes(
        &self,
        bytes: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, MobileRideDatabaseError> {
        self.inner
            .import_legacy_rgb_lighting_accessory_store_bytes(bytes)
            .map_err(crate::map_ride_database_error)
    }

    /// Reconciles SQLite lighting accessory storage with optional legacy preference bytes.
    ///
    /// When `legacy_store_bytes` is `Some`, attempts a one-time insert-if-absent so an existing
    /// SQLite row always wins, and returns `clear_legacy = true` only after SQLite succeeds.
    ///
    /// # Errors
    /// Returns [`MobileRideDatabaseError`] when the bytes are invalid or SQLite fails.
    pub fn reconcile_rgb_lighting_accessory_store(
        &self,
        legacy_store_bytes: Option<Vec<u8>>,
    ) -> Result<MobileRgbLightingReconciledStoreDto, MobileRideDatabaseError> {
        if let Some(bytes) = legacy_store_bytes {
            let authoritative = self
                .inner
                .import_legacy_rgb_lighting_accessory_store_bytes(bytes)
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileRgbLightingReconciledStoreDto {
                store_bytes: authoritative,
                clear_legacy: true,
            })
        } else {
            let authoritative = self
                .inner
                .rgb_lighting_accessory_store_bytes()
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileRgbLightingReconciledStoreDto {
                store_bytes: authoritative,
                clear_legacy: false,
            })
        }
    }
}

#[derive(Deserialize)]
struct LegacyEnvelope {
    record: String,
    #[serde(default, rename = "capabilitiesFingerprint")]
    capabilities_fingerprint: Option<String>,
}

pub(super) fn same_identifier(left: &str, right: &str) -> bool {
    left == right
        || Uuid::parse_str(left)
            .ok()
            .zip(Uuid::parse_str(right).ok())
            .is_some_and(|(left, right)| left == right)
}

pub(super) fn validate_identifier(
    identifier: &str,
    policy: MobileRgbLightingIdentifierPolicy,
) -> Option<String> {
    match policy {
        MobileRgbLightingIdentifierPolicy::UuidOnly => Uuid::parse_str(identifier)
            .ok()
            .map(|uuid| uuid.hyphenated().to_string().to_uppercase()),
        MobileRgbLightingIdentifierPolicy::PlatformScoped => {
            (!identifier.is_empty()).then(|| identifier.to_owned())
        }
    }
}

fn is_valid_identifier(identifier: &str, policy: MobileRgbLightingIdentifierPolicy) -> bool {
    validate_identifier(identifier, policy).is_some()
}

fn decode_base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Strict RFC 4648 standard base64 decoder matching Swift `JSONDecoder` default data encoding.
fn decode_base64_standard(input: &str) -> Result<Vec<u8>, ()> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(());
    }
    let chunks = bytes.as_chunks::<4>().0;
    let mut output = Vec::with_capacity(chunks.len() * 3);
    for (index, chunk) in chunks.iter().enumerate() {
        let is_last = index + 1 == chunks.len();
        let pad_len = if chunk[3] == b'=' {
            if chunk[2] == b'=' { 2 } else { 1 }
        } else {
            0
        };
        if pad_len > 0 && !is_last {
            return Err(());
        }
        let a = decode_base64_value(chunk[0]).ok_or(())?;
        let b = decode_base64_value(chunk[1]).ok_or(())?;
        match pad_len {
            0 => {
                let c = decode_base64_value(chunk[2]).ok_or(())?;
                let d = decode_base64_value(chunk[3]).ok_or(())?;
                output.push((a << 2) | (b >> 4));
                output.push((b << 4) | (c >> 2));
                output.push((c << 6) | d);
            }
            1 => {
                let c = decode_base64_value(chunk[2]).ok_or(())?;
                if c & 0b11 != 0 {
                    return Err(());
                }
                output.push((a << 2) | (b >> 4));
                output.push((b << 4) | (c >> 2));
            }
            2 => {
                if b & 0b1111 != 0 {
                    return Err(());
                }
                output.push((a << 2) | (b >> 4));
            }
            _ => return Err(()),
        }
    }
    Ok(output)
}

fn decode_legacy_record(
    bytes: &[u8],
    identifier_policy: MobileRgbLightingIdentifierPolicy,
) -> Result<(Arc<AccessoryRecord>, Option<String>), String> {
    if let Ok(envelope) = serde_json::from_slice::<LegacyEnvelope>(bytes) {
        let record_bytes = decode_base64_standard(&envelope.record)
            .map_err(|()| MobileRgbLightingRecordError::InvalidEncoding.to_string())?;
        let record = AccessoryRecord::decode(&record_bytes)
            .map_err(|error| MobileRgbLightingRecordError::from(error).to_string())?;
        if !is_valid_identifier(&record.platform_identifier(), identifier_policy) {
            return Err(INVALID_IDENTIFIER_ERROR.to_owned());
        }
        return Ok((Arc::new(record), envelope.capabilities_fingerprint));
    }

    let record = AccessoryRecord::decode(bytes)
        .map_err(|error| MobileRgbLightingRecordError::from(error).to_string())?;
    if !is_valid_identifier(&record.platform_identifier(), identifier_policy) {
        return Err(INVALID_IDENTIFIER_ERROR.to_owned());
    }
    Ok((Arc::new(record), None))
}

fn migrate_legacy_restore(
    keys: &MobileRgbLightingLegacyRestoreKeys,
    identifier_policy: MobileRgbLightingIdentifierPolicy,
    profile_version: u16,
) -> Option<Result<Arc<AccessoryRecord>, RgbLightingRecordError>> {
    let raw_identifier = keys.platform_identifier.as_deref()?;
    let identifier = validate_identifier(raw_identifier, identifier_policy)?;
    let enabled = keys.enabled?;
    let power_on = keys.power_on?;
    let red = u8::try_from(keys.red?).ok()?;
    let green = u8::try_from(keys.green?).ok()?;
    let blue = u8::try_from(keys.blue?).ok()?;
    let brightness = u8::try_from(keys.brightness?)
        .ok()
        .and_then(|percent| LightingBrightness::try_from_percent(percent).ok())?;

    let record = match AccessoryRecord::new(
        identifier,
        RgbLightingProfileKind::MelkOc21,
        profile_version,
    ) {
        Ok(record) => record,
        Err(error) => return Some(Err(error)),
    };
    let power = if power_on {
        LightingPowerState::On
    } else {
        LightingPowerState::Off
    };
    record.set_requested_state(Some(RgbLightingRequestedState::new(
        power,
        RgbColor::new(red, green, blue),
        brightness,
    )));
    // Legacy values are requests, not controller acknowledgement evidence.
    record.set_confirmation(RgbLightingConfirmationState::Unknown);
    record.set_restore_enabled(enabled);
    Some(Ok(Arc::new(record)))
}

/// Opens durable RGB lighting storage, performing one-time legacy envelope or restore-key
/// migration and initial vehicle selection inside Rust.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports owned boundary inputs"
)]
pub fn open_rgb_lighting_accessory_store(
    snapshot: MobileRgbLightingStorageSnapshot,
) -> MobileRgbLightingOpenResult {
    if let Some(store_bytes) = snapshot.store_bytes {
        let store = MobileRgbLightingAccessoryStore::load(Some(store_bytes));
        if store.load_error_message().is_none() {
            let _ = store.switch_vehicle(None);
        }
        return MobileRgbLightingOpenResult {
            store,
            receipt: MobileRgbLightingStorageReceipt::default(),
        };
    }

    if let Some(legacy_record_bytes) = snapshot.legacy_record_bytes {
        return match decode_legacy_record(&legacy_record_bytes, snapshot.identifier_policy) {
            Ok((record, fingerprint)) => {
                let store = MobileRgbLightingAccessoryStore::new();
                store.import_legacy_with_active(record, fingerprint);
                let receipt = match store.encode() {
                    Ok(encoded) => MobileRgbLightingStorageReceipt {
                        store_bytes_to_write: Some(encoded),
                        remove_legacy_record_keys: true,
                        remove_legacy_restore_keys: false,
                    },
                    Err(error) => {
                        store.set_load_error(error.to_string());
                        MobileRgbLightingStorageReceipt::default()
                    }
                };
                MobileRgbLightingOpenResult { store, receipt }
            }
            Err(message) => MobileRgbLightingOpenResult {
                store: MobileRgbLightingAccessoryStore::empty(Some(message)),
                receipt: MobileRgbLightingStorageReceipt::default(),
            },
        };
    }

    if let Some(keys) = snapshot.legacy_restore.as_ref() {
        match migrate_legacy_restore(
            keys,
            snapshot.identifier_policy,
            super::mobile_melk_lighting_profile_version(),
        ) {
            None => {}
            Some(Ok(record)) => {
                let store = MobileRgbLightingAccessoryStore::new();
                store.import_legacy_with_active(record, None);
                let receipt = match store.encode() {
                    Ok(encoded) => MobileRgbLightingStorageReceipt {
                        store_bytes_to_write: Some(encoded),
                        remove_legacy_record_keys: false,
                        remove_legacy_restore_keys: true,
                    },
                    Err(error) => {
                        store.set_load_error(error.to_string());
                        MobileRgbLightingStorageReceipt::default()
                    }
                };
                return MobileRgbLightingOpenResult { store, receipt };
            }
            Some(Err(error)) => {
                return MobileRgbLightingOpenResult {
                    store: MobileRgbLightingAccessoryStore::empty(Some(
                        MobileRgbLightingRecordError::from(error).to_string(),
                    )),
                    receipt: MobileRgbLightingStorageReceipt::default(),
                };
            }
        }
    }

    MobileRgbLightingOpenResult {
        store: MobileRgbLightingAccessoryStore::new(),
        receipt: MobileRgbLightingStorageReceipt::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MobileMelkLightingRestoreStateDto, MobileRgbLightingAccessoryRecord,
        MobileRgbLightingConfirmationStateDto, MobileRgbLightingProfileKindDto,
        mobile_melk_lighting_capabilities_fingerprint, mobile_melk_lighting_profile_version,
    };

    const A: &str = "11111111-1111-1111-1111-111111111111";
    const B: &str = "22222222-2222-2222-2222-222222222222";

    fn encode_base64_standard(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0];
            let b1 = chunk.get(1).copied().unwrap_or(0);
            let b2 = chunk.get(2).copied().unwrap_or(0);
            out.push(char::from(ALPHABET[usize::from(b0 >> 2)]));
            out.push(char::from(
                ALPHABET[usize::from(((b0 & 0b11) << 4) | (b1 >> 4))],
            ));
            if chunk.len() > 1 {
                out.push(char::from(
                    ALPHABET[usize::from(((b1 & 0b1111) << 2) | (b2 >> 6))],
                ));
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(char::from(ALPHABET[usize::from(b2 & 0b11_1111)]));
            } else {
                out.push('=');
            }
        }
        out
    }

    fn legacy_envelope_bytes(record: &[u8], fingerprint: Option<&str>) -> Vec<u8> {
        let encoded = encode_base64_standard(record);
        match fingerprint {
            Some(fp) => serde_json::to_vec(&serde_json::json!({
                "record": encoded,
                "capabilitiesFingerprint": fp,
            }))
            .unwrap(),
            None => serde_json::to_vec(&serde_json::json!({
                "record": encoded,
            }))
            .unwrap(),
        }
    }

    fn sample_legacy_keys(identifier: &str) -> MobileRgbLightingLegacyRestoreKeys {
        MobileRgbLightingLegacyRestoreKeys {
            enabled: Some(true),
            platform_identifier: Some(identifier.to_owned()),
            power_on: Some(true),
            red: Some(12),
            green: Some(34),
            blue: Some(56),
            brightness: Some(78),
        }
    }

    fn sample_state() -> MobileMelkLightingRestoreStateDto {
        MobileMelkLightingRestoreStateDto {
            power_on: true,
            red: 1,
            green: 2,
            blue: 3,
            brightness: 50,
            playback: None,
        }
    }

    #[test]
    fn base64_decoder_accepts_canonical_padding_and_rejects_malformed_input() {
        for input in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            b"abcd",
            &[0x00, 0xff, 0xfe, 0x80, 0x7f],
        ] {
            let encoded = encode_base64_standard(input);
            assert_eq!(decode_base64_standard(&encoded).unwrap(), input);
        }
        assert!(decode_base64_standard("abc").is_err());
        assert!(decode_base64_standard("ab!d").is_err());
        assert!(decode_base64_standard("a===").is_err());
        assert!(decode_base64_standard("ab==abcd").is_err());
        assert!(decode_base64_standard("ab c").is_err());
        // Non-zero trailing padding bits
        assert!(decode_base64_standard("AB==").is_err());
        assert!(decode_base64_standard("AAB=").is_err());
    }

    #[test]
    fn open_migrates_valid_legacy_restore_keys_with_receipt_and_unknown_confirmation() {
        let opened = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: None,
            legacy_restore: Some(sample_legacy_keys(&A.to_lowercase())),
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });

        assert_eq!(opened.store.load_error_message(), None);
        assert!(opened.receipt.store_bytes_to_write.is_some());
        assert!(!opened.receipt.remove_legacy_record_keys);
        assert!(opened.receipt.remove_legacy_restore_keys);

        let record = opened.store.active_record().unwrap();
        assert_eq!(record.platform_identifier(), A);
        assert!(record.restore_enabled());
        assert_eq!(
            record.requested_state(),
            Some(MobileMelkLightingRestoreStateDto {
                power_on: true,
                red: 12,
                green: 34,
                blue: 56,
                brightness: 78,
                playback: None,
            })
        );
        assert_eq!(
            record.confirmation(),
            MobileRgbLightingConfirmationStateDto::Unknown
        );
        assert_eq!(record.confirmed_state(), None);
        assert!(!opened.store.is_selected_compatible_with_current_profile());
    }

    #[test]
    fn open_rejects_invalid_or_incomplete_legacy_restore_keys_without_clamping() {
        let cases = [
            // Invalid UUID under UuidOnly
            sample_legacy_keys("legacy-melk"),
            // Out-of-range channels
            MobileRgbLightingLegacyRestoreKeys {
                red: Some(-1),
                ..sample_legacy_keys(A)
            },
            MobileRgbLightingLegacyRestoreKeys {
                green: Some(256),
                ..sample_legacy_keys(A)
            },
            MobileRgbLightingLegacyRestoreKeys {
                brightness: Some(101),
                ..sample_legacy_keys(A)
            },
            // Missing required key
            MobileRgbLightingLegacyRestoreKeys {
                blue: None,
                ..sample_legacy_keys(A)
            },
            MobileRgbLightingLegacyRestoreKeys {
                enabled: None,
                ..sample_legacy_keys(A)
            },
            MobileRgbLightingLegacyRestoreKeys {
                power_on: None,
                ..sample_legacy_keys(A)
            },
        ];

        for keys in cases {
            let opened = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
                store_bytes: None,
                legacy_record_bytes: None,
                legacy_restore: Some(keys),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            });
            assert!(opened.store.active_record().is_none());
            assert_eq!(opened.store.load_error_message(), None);
            assert_eq!(opened.receipt, MobileRgbLightingStorageReceipt::default());
        }
    }

    #[test]
    fn open_decodes_atomic_legacy_envelope_and_preserves_fingerprint_compatibility() {
        let record = MobileRgbLightingAccessoryRecord::new(
            A.to_owned(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            mobile_melk_lighting_profile_version(),
        )
        .unwrap();
        let state = sample_state();
        record.set_requested_state(Some(state)).unwrap();
        record.set_confirmed_state(Some(state)).unwrap();
        record.set_confirmation(MobileRgbLightingConfirmationStateDto::Confirmed);
        record.set_restore_enabled(true);

        let compatible = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: Some(legacy_envelope_bytes(
                &record.encode().unwrap(),
                Some(&mobile_melk_lighting_capabilities_fingerprint()),
            )),
            legacy_restore: Some(sample_legacy_keys(B)),
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        assert_eq!(compatible.store.load_error_message(), None);
        assert!(compatible.receipt.store_bytes_to_write.is_some());
        assert!(compatible.receipt.remove_legacy_record_keys);
        assert!(!compatible.receipt.remove_legacy_restore_keys);
        assert!(
            compatible
                .store
                .is_selected_compatible_with_current_profile()
        );
        assert_eq!(
            compatible
                .store
                .selected_restore_candidate()
                .unwrap()
                .requested_state,
            state
        );
        assert_eq!(
            compatible
                .store
                .active_record()
                .unwrap()
                .platform_identifier(),
            A
        );

        let outdated = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: Some(legacy_envelope_bytes(
                &record.encode().unwrap(),
                Some("stale-capabilities"),
            )),
            legacy_restore: None,
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        assert!(!outdated.store.is_selected_compatible_with_current_profile());
        assert!(outdated.store.selected_restore_candidate().is_none());
        let ensured = outdated
            .store
            .ensure_record(A.to_owned(), MobileRgbLightingIdentifierPolicy::UuidOnly);
        assert!(!ensured.created);
        assert_eq!(ensured.storage, MobileRgbLightingStorageReceipt::default());
        assert!(!outdated.store.is_selected_compatible_with_current_profile());
    }

    #[test]
    fn open_decodes_raw_legacy_record_without_fingerprint_and_backfills_on_ensure() {
        let record = MobileRgbLightingAccessoryRecord::new(
            A.to_owned(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            mobile_melk_lighting_profile_version(),
        )
        .unwrap();
        let opened = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: Some(record.encode().unwrap()),
            legacy_restore: None,
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        assert_eq!(opened.store.load_error_message(), None);
        assert!(opened.receipt.store_bytes_to_write.is_some());
        assert!(opened.receipt.remove_legacy_record_keys);
        assert!(!opened.store.is_selected_compatible_with_current_profile());

        let ensured = opened
            .store
            .ensure_record(A.to_owned(), MobileRgbLightingIdentifierPolicy::UuidOnly);
        assert!(!ensured.created);
        assert!(ensured.storage.store_bytes_to_write.is_some());
        assert!(ensured.storage.remove_legacy_record_keys);
        assert!(opened.store.is_selected_compatible_with_current_profile());
    }

    #[test]
    fn open_surfaces_corrupt_store_envelope_raw_and_future_version_without_resurrecting_legacy() {
        let record = MobileRgbLightingAccessoryRecord::new(
            A.to_owned(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            mobile_melk_lighting_profile_version(),
        )
        .unwrap();
        let mut future_wire: serde_json::Value =
            serde_json::from_slice(&record.encode().unwrap()).unwrap();
        future_wire["profile_version"] =
            serde_json::json!(mobile_melk_lighting_profile_version() + 1);
        let future_bytes = serde_json::to_vec(&future_wire).unwrap();

        let cases = [
            // Corrupt collection bytes with valid legacy record and restore keys
            MobileRgbLightingStorageSnapshot {
                store_bytes: Some(vec![0xff]),
                legacy_record_bytes: Some(record.encode().unwrap()),
                legacy_restore: Some(sample_legacy_keys(B)),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            },
            // Corrupt raw legacy record with valid restore keys
            MobileRgbLightingStorageSnapshot {
                store_bytes: None,
                legacy_record_bytes: Some(vec![0xff, 0x00]),
                legacy_restore: Some(sample_legacy_keys(B)),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            },
            // Corrupt payload inside valid JSON envelope
            MobileRgbLightingStorageSnapshot {
                store_bytes: None,
                legacy_record_bytes: Some(legacy_envelope_bytes(&[0xff, 0x00], Some("stale"))),
                legacy_restore: Some(sample_legacy_keys(B)),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            },
            // Invalid base64 inside valid JSON envelope
            MobileRgbLightingStorageSnapshot {
                store_bytes: None,
                legacy_record_bytes: Some(
                    serde_json::to_vec(&serde_json::json!({
                        "record": "not-base64!!!",
                        "capabilitiesFingerprint": "stale"
                    }))
                    .unwrap(),
                ),
                legacy_restore: Some(sample_legacy_keys(B)),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            },
            // Future profile version in canonical record
            MobileRgbLightingStorageSnapshot {
                store_bytes: None,
                legacy_record_bytes: Some(future_bytes),
                legacy_restore: Some(sample_legacy_keys(B)),
                identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
            },
        ];

        for snapshot in cases {
            let opened = open_rgb_lighting_accessory_store(snapshot);
            assert!(opened.store.active_record().is_none());
            assert!(opened.store.load_error_message().is_some());
            assert_eq!(opened.receipt, MobileRgbLightingStorageReceipt::default());
        }
    }

    #[test]
    fn open_enforces_identifier_policy_for_legacy_records_and_opaque_android_ids() {
        let non_uuid = MobileRgbLightingAccessoryRecord::new(
            "legacy-melk".to_owned(),
            MobileRgbLightingProfileKindDto::MelkOc21,
            mobile_melk_lighting_profile_version(),
        )
        .unwrap();

        let rejected = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: Some(non_uuid.encode().unwrap()),
            legacy_restore: None,
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        assert!(rejected.store.active_record().is_none());
        assert_eq!(
            rejected.store.load_error_message().as_deref(),
            Some(INVALID_IDENTIFIER_ERROR)
        );
        assert_eq!(rejected.receipt, MobileRgbLightingStorageReceipt::default());

        let android = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: None,
            legacy_restore: None,
            identifier_policy: MobileRgbLightingIdentifierPolicy::PlatformScoped,
        });
        let ensured = android.store.ensure_record(
            "AA:BB:CC:DD:EE:FF".to_owned(),
            MobileRgbLightingIdentifierPolicy::PlatformScoped,
        );
        assert!(ensured.created);
        assert!(ensured.storage.store_bytes_to_write.is_some());
        assert_eq!(
            android.store.active_record().unwrap().platform_identifier(),
            "AA:BB:CC:DD:EE:FF"
        );
        assert!(android.store.is_selected_compatible_with_current_profile());
    }

    #[test]
    fn switch_vehicle_adopts_migrated_legacy_once_clears_corrupt_error_and_forget_emits_cleanup() {
        let opened = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: None,
            legacy_record_bytes: None,
            legacy_restore: Some(sample_legacy_keys(A)),
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        let adopt_receipt = opened.store.switch_vehicle(Some("aero".to_owned()));
        assert!(adopt_receipt.store_bytes_to_write.is_some());
        assert!(adopt_receipt.remove_legacy_record_keys);
        assert_eq!(
            opened
                .store
                .active_record()
                .unwrap()
                .vehicle_identifier()
                .as_deref(),
            Some("aero")
        );

        let no_op_receipt = opened.store.switch_vehicle(Some("other".to_owned()));
        assert_eq!(no_op_receipt, MobileRgbLightingStorageReceipt::default());
        assert!(opened.store.active_record().is_none());

        let reselect_receipt = opened.store.switch_vehicle(Some("aero".to_owned()));
        assert_eq!(reselect_receipt, MobileRgbLightingStorageReceipt::default());
        assert_eq!(
            opened.store.active_record().unwrap().platform_identifier(),
            A
        );

        let forget_receipt = opened.store.forget_selected();
        assert!(forget_receipt.store_bytes_to_write.is_some());
        assert!(forget_receipt.remove_legacy_record_keys);
        assert!(forget_receipt.remove_legacy_restore_keys);
        assert!(opened.store.active_record().is_none());

        let corrupt = open_rgb_lighting_accessory_store(MobileRgbLightingStorageSnapshot {
            store_bytes: Some(vec![0xff]),
            legacy_record_bytes: None,
            legacy_restore: None,
            identifier_policy: MobileRgbLightingIdentifierPolicy::UuidOnly,
        });
        assert!(corrupt.store.load_error_message().is_some());
        let switch_after_corrupt = corrupt.store.switch_vehicle(Some("aero".to_owned()));
        assert_eq!(
            switch_after_corrupt,
            MobileRgbLightingStorageReceipt::default()
        );
        assert_eq!(corrupt.store.load_error_message(), None);
        assert!(corrupt.store.active_record().is_none());
    }

    fn temp_database_path(label: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        std::env::temp_dir().join(format!("cutout-rgb-storage-{label}-{nonce}.sqlite"))
    }

    fn open_temp_database(path: &std::path::Path) -> Arc<RideDatabaseHandle> {
        crate::open_ride_database(path.to_string_lossy().into_owned())
            .expect("open isolated test database")
    }

    #[test]
    fn sqlite_store_round_trips_and_reconciles_legacy_bytes_without_overwriting_existing_row() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = temp_database_path("reconcile");
        {
            let database = open_temp_database(&path);
            assert_eq!(
                database
                    .rgb_lighting_accessory_store_bytes()
                    .expect("read empty"),
                None
            );
            assert_eq!(
                database
                    .reconcile_rgb_lighting_accessory_store(None)
                    .expect("reconcile empty"),
                MobileRgbLightingReconciledStoreDto {
                    store_bytes: None,
                    clear_legacy: false,
                }
            );
            assert_eq!(
                database
                    .reconcile_rgb_lighting_accessory_store(Some(b"first".to_vec()))
                    .expect("import first"),
                MobileRgbLightingReconciledStoreDto {
                    store_bytes: Some(b"first".to_vec()),
                    clear_legacy: true,
                }
            );
            assert_eq!(
                database
                    .import_legacy_rgb_lighting_accessory_store_bytes(b"second".to_vec())
                    .expect("ignore second"),
                Some(b"first".to_vec())
            );
        }
        {
            let reopened = open_temp_database(&path);
            assert_eq!(
                reopened
                    .reconcile_rgb_lighting_accessory_store(Some(b"third".to_vec()))
                    .expect("existing row wins"),
                MobileRgbLightingReconciledStoreDto {
                    store_bytes: Some(b"first".to_vec()),
                    clear_legacy: true,
                }
            );
            assert_eq!(
                reopened
                    .reconcile_rgb_lighting_accessory_store(None)
                    .expect("read persisted"),
                MobileRgbLightingReconciledStoreDto {
                    store_bytes: Some(b"first".to_vec()),
                    clear_legacy: false,
                }
            );
            reopened
                .save_rgb_lighting_accessory_store_bytes(Vec::new())
                .expect("save empty row");
            assert_eq!(
                reopened
                    .reconcile_rgb_lighting_accessory_store(Some(b"legacy".to_vec()))
                    .expect("empty row still wins over legacy"),
                MobileRgbLightingReconciledStoreDto {
                    store_bytes: Some(Vec::new()),
                    clear_legacy: true,
                }
            );
        }
        let _ = std::fs::remove_file(path);
    }
}
