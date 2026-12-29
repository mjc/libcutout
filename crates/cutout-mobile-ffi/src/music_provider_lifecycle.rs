//! Thin mobile projection of the Rust-owned provider lifecycle.

use std::sync::{Arc, Mutex, PoisonError};

use cutout_application::music::provider_lifecycle as application;
use cutout_core::MonotonicTimestamp;
use cutout_music::callback_epoch::{
    AuthorizationTransactionKind, AuthorizationTransactionMatch, CallbackEpochMatch,
};
use cutout_music::connection::MusicConnectionCallback;
use cutout_music::ids::{
    ArtworkRequestId, ArtworkRetryId, AuthorizationId, CommandFeedbackId, ConnectionAttemptId,
    EstablishedConnectionId, HistoryTransitionId, MonitorId, ObservationRevision, PlayHandoffId,
    PlayerStateRequestId, ProviderSessionId, TransportRequestId,
};
use cutout_music::player_request::{MusicPlayerRequestCompletion, MusicPlayerRequestExpiration};
use cutout_music::provider_lifecycle::{
    MusicConnectionAttemptAdmission, MusicConnectionAttemptEffect, MusicConnectionEffect,
    MusicPlaybackTransport, MusicProviderWorkState, MusicTransportCompletion,
    MusicTransportOutcome, MusicTransportOwner,
};
use cutout_music::{
    MusicHistoryTransitionAcknowledgement, MusicMonitorRequest, MusicMonitorResume,
    MusicMonitorStart,
};

use crate::{
    CoreMusicCapabilities, CoreMusicCommand, CoreMusicItem, CoreMusicPlaybackState,
    CoreMusicSnapshot, MobileMusicCapabilitiesDto, MobileMusicCommandDto,
    MobileMusicHistoryPolicyDto, MobileMusicItemDto, MobileMusicPlaybackStateDto,
    MobileMusicProviderDto, MobileMusicRideEventKindDto, MobileMusicSnapshotDto,
    MobileRideMapCoreErrorDto, RideDatabaseHandle,
};

/// Durable future-ride listening-history preference with Rust-owned ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicHistoryPolicySnapshot {
    pub policy: MobileMusicHistoryPolicyDto,
    pub revision: u64,
    pub initialized: bool,
}

/// Identity and optimistic projection for one requested preference update.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicHistoryPolicyRequest {
    pub request_id: u64,
    pub revision: u64,
    pub policy: MobileMusicHistoryPolicyDto,
}

/// Result of reconciling one durable preference write.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicHistoryPolicyCommitStatus {
    Committed,
    Superseded,
    Failed { message: String },
}

/// Current authoritative state after an update was committed, superseded or failed.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicHistoryPolicyCommitResult {
    pub request_id: u64,
    pub requested_revision: u64,
    pub requested_policy: MobileMusicHistoryPolicyDto,
    pub status: MobileMusicHistoryPolicyCommitStatus,
    pub current: MobileMusicHistoryPolicySnapshot,
}

#[derive(Clone, Copy, Debug)]
struct PendingMusicHistoryPolicy {
    request: MobileMusicHistoryPolicyRequest,
}

#[derive(Debug)]
struct MusicHistoryPolicyOwnerState {
    current: MobileMusicHistoryPolicySnapshot,
    next_request_id: u64,
    next_revision: u64,
    pending: Option<PendingMusicHistoryPolicy>,
}

/// Serializes default-policy writes and prevents stale failures from rolling back newer edits.
#[derive(Debug, uniffi::Object)]
pub struct MobileMusicHistoryPolicyOwner {
    database: Arc<RideDatabaseHandle>,
    state: Mutex<MusicHistoryPolicyOwnerState>,
    write_lock: Mutex<()>,
}

impl MobileMusicHistoryPolicyOwner {
    fn read_or_import(
        database: &RideDatabaseHandle,
        legacy_policy: Option<String>,
    ) -> Result<MobileMusicHistoryPolicySnapshot, crate::MobileRideDatabaseError> {
        let current = database
            .inner
            .default_music_history_policy()
            .map_err(crate::map_ride_database_error)?;
        let current = if current.initialized {
            current
        } else if let Some(legacy) = legacy_policy {
            let policy = music_history_policy_from_storage(Some(legacy));
            database
                .inner
                .import_legacy_default_music_history_policy(policy.into())
                .map_err(crate::map_ride_database_error)?
        } else {
            current
        };
        Ok(MobileMusicHistoryPolicySnapshot {
            policy: current.policy.into(),
            revision: current.revision,
            initialized: current.initialized,
        })
    }
}

#[uniffi::export]
impl MobileMusicHistoryPolicyOwner {
    /// Loads the persisted choice and imports a legacy platform value only for a fresh database.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading or importing the persisted policy fails.
    #[uniffi::constructor]
    pub fn new(
        database: Arc<RideDatabaseHandle>,
        legacy_policy: Option<String>,
    ) -> Result<Arc<Self>, crate::MobileRideDatabaseError> {
        let current = Self::read_or_import(&database, legacy_policy)?;
        let next_revision = current.revision.saturating_add(1);
        Ok(Arc::new(Self {
            database,
            state: Mutex::new(MusicHistoryPolicyOwnerState {
                current,
                next_request_id: 1,
                next_revision,
                pending: None,
            }),
            write_lock: Mutex::new(()),
        }))
    }

    pub fn snapshot(&self) -> MobileMusicHistoryPolicySnapshot {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .current
    }

    /// Reserves a revision before asynchronous persistence begins.
    pub fn begin_update(
        &self,
        policy: MobileMusicHistoryPolicyDto,
    ) -> MobileMusicHistoryPolicyRequest {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let request = MobileMusicHistoryPolicyRequest {
            request_id: state.next_request_id,
            revision: state.next_revision,
            policy,
        };
        state.next_request_id = state.next_request_id.saturating_add(1);
        state.next_revision = state.next_revision.saturating_add(1);
        state.pending = Some(PendingMusicHistoryPolicy { request });
        request
    }

    /// Persists a reserved update, ignoring work superseded before it reached SQLite.
    pub fn commit_update(&self, request_id: u64) -> MobileMusicHistoryPolicyCommitResult {
        let _write = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let request = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.pending.map(|pending| pending.request)
        };
        let Some(request) = request.filter(|request| request.request_id == request_id) else {
            return self.result(
                request_id,
                0,
                MobileMusicHistoryPolicyDto::Disabled,
                MobileMusicHistoryPolicyCommitStatus::Superseded,
            );
        };
        let write = self
            .database
            .inner
            .save_default_music_history_policy(request.policy.into());
        let status = match write {
            Ok(saved) => {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.current = MobileMusicHistoryPolicySnapshot {
                    policy: saved.policy.into(),
                    revision: saved.revision,
                    initialized: saved.initialized,
                };
                if state
                    .pending
                    .is_some_and(|pending| pending.request.request_id == request_id)
                {
                    state.pending = None;
                    MobileMusicHistoryPolicyCommitStatus::Committed
                } else {
                    MobileMusicHistoryPolicyCommitStatus::Superseded
                }
            }
            Err(error) => self.reconcile_failure(request_id, error.to_string()),
        };
        self.result(request_id, request.revision, request.policy, status)
    }

    fn reconcile_failure(
        &self,
        request_id: u64,
        message: String,
    ) -> MobileMusicHistoryPolicyCommitStatus {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state
            .pending
            .is_some_and(|pending| pending.request.request_id == request_id)
        {
            state.pending = None;
            MobileMusicHistoryPolicyCommitStatus::Failed { message }
        } else {
            MobileMusicHistoryPolicyCommitStatus::Superseded
        }
    }

    fn result(
        &self,
        request_id: u64,
        revision: u64,
        policy: MobileMusicHistoryPolicyDto,
        status: MobileMusicHistoryPolicyCommitStatus,
    ) -> MobileMusicHistoryPolicyCommitResult {
        MobileMusicHistoryPolicyCommitResult {
            request_id,
            requested_revision: revision,
            requested_policy: policy,
            status,
            current: self.snapshot(),
        }
    }
}

/// Authoritative music-provider selection and legacy-migration receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderPreferenceDto {
    /// Decoded provider selection, defaulting to Apple Music when unset or unrecognized.
    pub provider: MobileMusicProviderDto,
    /// True when a supplied legacy value was accepted by Rust and may be cleared from platform storage.
    pub clear_legacy_key: bool,
}

/// Authoritative music-monitoring preference and legacy-migration receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicMonitoringPreferenceDto {
    /// Authoritative stored monitoring preference (`false` when unset).
    pub enabled: bool,
    /// True when a supplied legacy value was accepted by Rust and may be cleared from platform storage.
    pub clear_legacy_key: bool,
}

/// Authoritative Spotify monitoring opt-out preference and legacy-migration receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicSpotifyOptOutPreferenceDto {
    /// Authoritative stored Spotify opt-out preference (`false` when unset).
    pub opted_out: bool,
    /// True when a supplied legacy value was accepted by Rust and may be cleared from platform storage.
    pub clear_legacy_key: bool,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Loads the durable music-provider selection decoded via the shared Rust contract.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading SQLite preferences fails.
    pub fn music_selected_provider(
        &self,
    ) -> Result<MobileMusicProviderDto, crate::MobileRideDatabaseError> {
        let raw = self
            .inner
            .music_selected_provider()
            .map_err(crate::map_ride_database_error)?;
        Ok(music_preferences_from_storage(raw, None).provider)
    }

    /// Persists the selected music provider in SQLite and returns the authoritative decoded value.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if persisting the preference fails.
    pub fn save_music_selected_provider(
        &self,
        provider: MobileMusicProviderDto,
    ) -> Result<MobileMusicProviderDto, crate::MobileRideDatabaseError> {
        let key = music_provider_profile(provider).storage_key;
        let saved = self
            .inner
            .save_music_selected_provider(Some(key))
            .map_err(crate::map_ride_database_error)?;
        Ok(music_provider_from_storage(saved))
    }

    /// Resolves the authoritative music-provider selection, importing a legacy raw key only once.
    ///
    /// Raw unknown keys within the SQLite byte bound are preserved non-destructively while still
    /// decoding safely to Apple Music. Existing initialized SQLite choices always win over
    /// `legacy_provider`. When `clear_legacy_key` is `true`, the platform may remove its old key.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading or importing the preference fails.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns strings at this boundary"
    )]
    pub fn resolve_music_selected_provider(
        &self,
        legacy_provider: Option<String>,
    ) -> Result<MobileMusicProviderPreferenceDto, crate::MobileRideDatabaseError> {
        if let Some(raw_legacy) = legacy_provider {
            let stored = self
                .inner
                .import_legacy_music_selected_provider(Some(raw_legacy))
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicProviderPreferenceDto {
                provider: music_preferences_from_storage(stored, None).provider,
                clear_legacy_key: true,
            })
        } else {
            let stored = self
                .inner
                .music_selected_provider()
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicProviderPreferenceDto {
                provider: music_preferences_from_storage(stored, None).provider,
                clear_legacy_key: false,
            })
        }
    }

    /// Loads the durable music-monitoring preference, defaulting to `false` when unset.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading SQLite preferences fails.
    pub fn music_monitoring_enabled(&self) -> Result<bool, crate::MobileRideDatabaseError> {
        let raw = self
            .inner
            .music_monitoring_enabled()
            .map_err(crate::map_ride_database_error)?;
        Ok(music_monitoring_enabled_from_storage(raw))
    }

    /// Persists whether music monitoring is enabled in SQLite.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if persisting the preference fails.
    pub fn save_music_monitoring_enabled(
        &self,
        enabled: bool,
    ) -> Result<bool, crate::MobileRideDatabaseError> {
        self.inner
            .save_music_monitoring_enabled(enabled)
            .map_err(crate::map_ride_database_error)
    }

    /// Resolves the authoritative music-monitoring preference, importing a legacy value only once.
    ///
    /// Existing SQLite values always win over `legacy_enabled`. When `clear_legacy_key` is `true`,
    /// the platform may remove its old key.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading or importing the preference fails.
    pub fn resolve_music_monitoring_enabled(
        &self,
        legacy_enabled: Option<bool>,
    ) -> Result<MobileMusicMonitoringPreferenceDto, crate::MobileRideDatabaseError> {
        if let Some(raw_legacy) = legacy_enabled {
            let stored = self
                .inner
                .import_legacy_music_monitoring_enabled(raw_legacy)
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicMonitoringPreferenceDto {
                enabled: stored,
                clear_legacy_key: true,
            })
        } else {
            let raw = self
                .inner
                .music_monitoring_enabled()
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicMonitoringPreferenceDto {
                enabled: music_monitoring_enabled_from_storage(raw),
                clear_legacy_key: false,
            })
        }
    }

    /// Loads the durable Spotify monitoring opt-out preference, defaulting to `false` when unset.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading SQLite preferences fails.
    pub fn spotify_monitoring_opt_out(&self) -> Result<bool, crate::MobileRideDatabaseError> {
        let raw = self
            .inner
            .spotify_monitoring_opt_out()
            .map_err(crate::map_ride_database_error)?;
        Ok(music_spotify_monitoring_opt_out_from_storage(raw))
    }

    /// Persists whether Spotify monitoring is opted out in SQLite.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if persisting the preference fails.
    pub fn save_spotify_monitoring_opt_out(
        &self,
        opted_out: bool,
    ) -> Result<bool, crate::MobileRideDatabaseError> {
        self.inner
            .save_spotify_monitoring_opt_out(opted_out)
            .map_err(crate::map_ride_database_error)
    }

    /// Resolves the authoritative Spotify monitoring opt-out, importing a legacy value only once.
    ///
    /// Existing SQLite values always win over `legacy_opted_out`. When `clear_legacy_key` is
    /// `true`, the platform may remove its old key.
    ///
    /// # Errors
    /// Returns a [`crate::MobileRideDatabaseError`] if reading or importing the preference fails.
    pub fn resolve_spotify_monitoring_opt_out(
        &self,
        legacy_opted_out: Option<bool>,
    ) -> Result<MobileMusicSpotifyOptOutPreferenceDto, crate::MobileRideDatabaseError> {
        if let Some(raw_legacy) = legacy_opted_out {
            let stored = self
                .inner
                .import_legacy_spotify_monitoring_opt_out(raw_legacy)
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicSpotifyOptOutPreferenceDto {
                opted_out: stored,
                clear_legacy_key: true,
            })
        } else {
            let raw = self
                .inner
                .spotify_monitoring_opt_out()
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileMusicSpotifyOptOutPreferenceDto {
                opted_out: music_spotify_monitoring_opt_out_from_storage(raw),
                clear_legacy_key: false,
            })
        }
    }
}

/// Snapshot of Rust-owned music coordinator correlation, policy, sequence, and failure state.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicCoordinatorStateSnapshot {
    pub correlation_ride_id: Option<String>,
    pub history_policy: MobileMusicHistoryPolicyDto,
    pub last_recorded_sequence: Option<u64>,
    pub previous_ride_history_failure: Option<crate::MobileMusicHistoryTerminalFailure>,
}

/// Outcome of adopting a music-history policy on the Rust coordinator state owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicPolicyTransition {
    pub previous_policy: MobileMusicHistoryPolicyDto,
    pub current_policy: MobileMusicHistoryPolicyDto,
    pub reset_observation_baselines: bool,
}

#[derive(Debug)]
struct MusicCoordinatorState {
    correlation_ride_id: Option<String>,
    history_policy: MobileMusicHistoryPolicyDto,
    last_recorded_sequence: Option<u64>,
    previous_ride_history_failure: Option<crate::MobileMusicHistoryTerminalFailure>,
}

impl Default for MusicCoordinatorState {
    fn default() -> Self {
        Self {
            correlation_ride_id: None,
            history_policy: MobileMusicHistoryPolicyDto::Disabled,
            last_recorded_sequence: None,
            previous_ride_history_failure: None,
        }
    }
}

/// Thread-safe Rust owner for coordinator correlation identity, active policy, last sequence,
/// and retained terminal-failure diagnostics.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileMusicCoordinatorStateOwner {
    state: Mutex<MusicCoordinatorState>,
}

#[uniffi::export]
impl MobileMusicCoordinatorStateOwner {
    /// Creates an idle coordinator state owner with history disabled.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Returns the current projected coordinator state.
    #[must_use]
    pub fn snapshot(&self) -> MobileMusicCoordinatorStateSnapshot {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        MobileMusicCoordinatorStateSnapshot {
            correlation_ride_id: state.correlation_ride_id.clone(),
            history_policy: state.history_policy,
            last_recorded_sequence: state.last_recorded_sequence,
            previous_ride_history_failure: state.previous_ride_history_failure.clone(),
        }
    }

    /// Clears retained terminal-failure diagnostics after explicit history deletion.
    pub fn clear_presentation_history_failures(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.previous_ride_history_failure = None;
    }

    /// Retains the latest closed/replaced ride terminal-failure proof.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns records at this boundary"
    )]
    pub fn record_previous_ride_history_failure(
        &self,
        failure: crate::MobileMusicHistoryTerminalFailure,
    ) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.previous_ride_history_failure = Some(failure);
    }

    /// Records the latest committed listening-history sequence number.
    pub fn record_sequence(&self, sequence: u64) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.last_recorded_sequence = Some(sequence);
    }

    /// Drops correlation identity and recorded sequence, then resets lifecycle correlation.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns Arc arguments at this boundary"
    )]
    pub fn reset_provider_correlation(&self, lifecycle: Arc<MobileMusicProviderLifecycle>) {
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.correlation_ride_id = None;
            state.last_recorded_sequence = None;
        }
        lifecycle.reset_observation_correlation();
    }

    /// Updates correlation ride identity and resets lifecycle correlation when the ride changed.
    ///
    /// Returns `true` when correlation was reset for a new or cleared ride identity.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns arguments at this boundary"
    )]
    pub fn reconcile_correlation_ride(
        &self,
        ride_id: Option<String>,
        lifecycle: Arc<MobileMusicProviderLifecycle>,
    ) -> bool {
        let changed = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.correlation_ride_id == ride_id {
                false
            } else {
                state.correlation_ride_id = ride_id;
                state.last_recorded_sequence = None;
                true
            }
        };
        if changed {
            lifecycle.reset_observation_correlation();
        }
        changed
    }

    /// Adopts a history policy and resets lifecycle observation baselines when Rust requires it.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns Arc arguments at this boundary"
    )]
    pub fn adopt_history_policy(
        &self,
        policy: MobileMusicHistoryPolicyDto,
        lifecycle: Arc<MobileMusicProviderLifecycle>,
    ) -> MobileMusicPolicyTransition {
        let previous_policy = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let prior = state.history_policy;
            state.history_policy = policy;
            prior
        };
        let reset_observation_baselines = match (previous_policy, policy) {
            (
                MobileMusicHistoryPolicyDto::Disabled,
                MobileMusicHistoryPolicyDto::OpaqueItem
                | MobileMusicHistoryPolicyDto::HumanReadable,
            )
            | (_, MobileMusicHistoryPolicyDto::Disabled) => true,
            (
                MobileMusicHistoryPolicyDto::OpaqueItem
                | MobileMusicHistoryPolicyDto::HumanReadable,
                MobileMusicHistoryPolicyDto::OpaqueItem
                | MobileMusicHistoryPolicyDto::HumanReadable,
            ) => false,
        };
        if reset_observation_baselines {
            lifecycle.reset_observation_baselines();
        }
        MobileMusicPolicyTransition {
            previous_policy,
            current_policy: policy,
            reset_observation_baselines,
        }
    }
}

/// Platform interface selected by the Rust provider contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderInterface {
    /// Observe and control Apple's Music app.
    AppleMusicSystemPlayer,
    /// Observe and control Spotify through its local SDK when available.
    SpotifyAppRemote,
    /// Explicit app opening only; playback and history are unavailable.
    AppHandoffOnly,
}

/// Stable storage and localized presentation keys for a music provider.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderProfile {
    pub interface: MobileMusicProviderInterface,
    pub storage_key: String,
    pub title_key: String,
    pub unavailable_key: Option<String>,
}

/// Returns provider capabilities and presentation keys without platform policy.
#[uniffi::export]
#[must_use]
pub fn music_provider_profile(provider: MobileMusicProviderDto) -> MobileMusicProviderProfile {
    let profile = application::provider_profile(provider.into());
    let interface = match profile.interface {
        application::ProviderInterface::AppleMusicSystemPlayer => {
            MobileMusicProviderInterface::AppleMusicSystemPlayer
        }
        application::ProviderInterface::SpotifyAppRemote => {
            MobileMusicProviderInterface::SpotifyAppRemote
        }
        application::ProviderInterface::AppHandoffOnly => {
            MobileMusicProviderInterface::AppHandoffOnly
        }
    };
    MobileMusicProviderProfile {
        interface,
        storage_key: profile.storage_key.to_owned(),
        title_key: profile.title_key.to_owned(),
        unavailable_key: profile.unavailable_key.map(str::to_owned),
    }
}

/// Restores the durable provider selection, preserving the Apple Music default.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI owns strings at this boundary.
pub fn music_provider_from_storage(value: Option<String>) -> MobileMusicProviderDto {
    application::provider_from_storage(value.as_deref()).into()
}

/// Stable storage key for a ride listening-history retention policy.
#[uniffi::export]
#[must_use]
pub fn music_history_policy_storage_key(policy: MobileMusicHistoryPolicyDto) -> String {
    match policy {
        MobileMusicHistoryPolicyDto::Disabled => "disabled",
        MobileMusicHistoryPolicyDto::OpaqueItem => "opaque_item",
        MobileMusicHistoryPolicyDto::HumanReadable => "human_readable",
    }
    .to_owned()
}

/// Restores the durable ride listening-history policy, preserving the disabled default.
///
/// Unknown, empty, or malformed values never enable history tracking.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI owns strings at this boundary.
pub fn music_history_policy_from_storage(value: Option<String>) -> MobileMusicHistoryPolicyDto {
    match value.as_deref() {
        Some("opaque_item") => MobileMusicHistoryPolicyDto::OpaqueItem,
        Some("human_readable") => MobileMusicHistoryPolicyDto::HumanReadable,
        _ => MobileMusicHistoryPolicyDto::Disabled,
    }
}

/// Decoded music preferences and optional non-destructive migration keys.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicStoredPreferences {
    /// Selected provider, defaulting to Apple Music when unset or unrecognized.
    pub provider: MobileMusicProviderDto,
    /// Future-ride listening-history retention policy, defaulting to Disabled.
    pub history_policy: MobileMusicHistoryPolicyDto,
    /// Replacement provider storage key to persist only when Rust requests a migration.
    pub migrated_provider_key: Option<String>,
    /// Replacement history-policy storage key to persist only when Rust requests a migration.
    pub migrated_history_policy_key: Option<String>,
}

/// Decodes durable music provider and history-policy preferences with safe defaults.
///
/// Unset and unrecognized values fall back to Apple Music and Disabled without
/// requesting a destructive overwrite of stored data.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI owns strings at this boundary.
pub fn music_preferences_from_storage(
    provider: Option<String>,
    history_policy: Option<String>,
) -> MobileMusicStoredPreferences {
    MobileMusicStoredPreferences {
        provider: music_provider_from_storage(provider),
        history_policy: music_history_policy_from_storage(history_policy),
        migrated_provider_key: None,
        migrated_history_policy_key: None,
    }
}

/// Restores the durable provider-monitoring choice, defaulting to disabled.
///
/// The platform owns reading and writing its preference store; Rust owns the
/// meaning of an absent value across native implementations.
#[uniffi::export]
#[must_use]
pub fn music_monitoring_enabled_from_storage(value: Option<bool>) -> bool {
    value.unwrap_or(false)
}

/// Restores the durable compact-player visibility choice, defaulting to visible.
#[uniffi::export]
#[must_use]
pub fn music_compact_player_hidden_from_storage(value: Option<bool>) -> bool {
    value.unwrap_or(false)
}

/// Restores Android's durable Spotify monitoring opt-out, defaulting to opted in.
#[uniffi::export]
#[must_use]
pub fn music_spotify_monitoring_opt_out_from_storage(value: Option<bool>) -> bool {
    value.unwrap_or(false)
}

/// Projects the supported local `SoundCloud` snapshot with no invented observations.
#[uniffi::export]
#[must_use]
pub fn soundcloud_unavailable_snapshot(now_ms: u64) -> MobileMusicSnapshotDto {
    (&application::soundcloud_unavailable_snapshot(now_ms)).into()
}

/// Capability-checked, session-owned `SoundCloud` command effect.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSoundCloudCommandAdmission {
    /// No public interface supports this command.
    Refused,
    /// The provider session is stale or another transport effect is pending.
    Unavailable,
    /// Execute this local app opening and return the platform result.
    Handoff {
        url: String,
        effect: MobileMusicTransportEffect,
    },
}

/// Matches callback paths with only empty/slash root equivalence.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // UniFFI owns strings at this boundary.
pub fn music_callback_path_matches(expected: String, actual: String) -> bool {
    application::callback_path_matches(&expected, &actual)
}

/// Localized title key preserving playback state when track metadata is absent.
#[uniffi::export]
#[must_use]
pub fn music_playback_title_key(state: MobileMusicPlaybackStateDto) -> String {
    application::playback_title_key(CoreMusicPlaybackState::from(state)).to_owned()
}

/// Playback transport selected from live App Remote and authorization capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicPlaybackTransport {
    /// Local Spotify playback control, which also works offline.
    AppRemote,
    /// Spotify account playback API fallback.
    WebApi,
    /// No authorized playback path is available.
    Unavailable,
}

impl From<MusicPlaybackTransport> for MobileMusicPlaybackTransport {
    fn from(value: MusicPlaybackTransport) -> Self {
        match value {
            MusicPlaybackTransport::AppRemote => Self::AppRemote,
            MusicPlaybackTransport::WebApi => Self::WebApi,
            MusicPlaybackTransport::Unavailable => Self::Unavailable,
        }
    }
}

/// Chooses local playback first and Web API only when App Remote is unavailable.
#[uniffi::export]
#[must_use]
pub fn music_playback_transport(
    app_remote_connected: bool,
    web_playback_authorized: bool,
) -> MobileMusicPlaybackTransport {
    application::playback_transport(app_remote_connected, web_playback_authorized).into()
}

/// User intent for the next foreground provider start.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderMonitorRequest {
    /// Observe using existing provider authorization.
    Observe,
    /// Consume one explicit user authorization grant.
    Authorize,
}

/// Work admitted for one foreground provider start.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderMonitorStart {
    /// Observe using existing provider authorization.
    Observe,
    /// Launch authorization when credentials are unavailable.
    Authorize,
}

/// One foreground monitor effect admitted by the Rust reducer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderMonitorEffect {
    /// Rust-owned task identity.
    pub generation: MobileMusicMonitorId,
    /// Provider start mode.
    pub start: MobileMusicProviderMonitorStart,
}

/// Rust-owned monitor generation identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicMonitorId {
    pub value: u64,
}

/// Rust-owned provider session identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderSessionId {
    pub value: u64,
}

/// Rust-owned authorization transaction identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicAuthorizationId {
    pub value: u64,
}

/// Rust-owned connection attempt identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicConnectionAttemptId {
    pub value: u64,
}

/// Rust-issued identity proving that a connection attempt was established.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicEstablishedConnectionId {
    pub value: u64,
}

/// Rust-owned player-state request identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicPlayerStateRequestId {
    pub value: u64,
}

/// Rust-owned artwork request identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicArtworkRequestId {
    pub value: u64,
}

/// Rust-owned artwork retry identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicArtworkRetryId {
    pub value: u64,
}

/// Rust-owned command feedback identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicCommandFeedbackId {
    pub value: u64,
}

/// Rust-owned identity for playback dispatched by a provider app handoff.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicPlayHandoffId {
    pub value: u64,
}

/// Rust-owned transport request identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicTransportRequestId {
    pub value: u64,
}

/// Rust-owned identity for one transition awaiting durable acknowledgement.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicHistoryTransitionId {
    pub value: u64,
}

/// Command-confirmed transition awaiting durable history handling.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicHistoryTransition {
    pub id: MobileMusicHistoryTransitionId,
    pub snapshot: MobileMusicSnapshotDto,
    pub kind: MobileMusicRideEventKindDto,
    pub wall_clock_at_ms: u64,
    pub clock_uncertainty_ms: u64,
}

/// Canonical observation and optional ride-history transition chosen by Rust.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicObservationDecision {
    /// Canonical snapshot used by presentation and persistence.
    pub snapshot: MobileMusicSnapshotDto,
    /// Oldest confirmed transition still awaiting durable handling.
    pub history_transition: Option<MobileMusicHistoryTransition>,
}

/// Rust-owned observation revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicObservationRevision {
    pub value: u64,
}

/// One Rust-issued monitor poll effect and its absolute monotonic deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicMonitorPollEffect {
    /// Rust-owned effect identity.
    pub id: MobileMusicMonitorId,
    /// Absolute monotonic deadline in milliseconds.
    pub deadline_ms: u64,
}

macro_rules! timed_effect {
    ($name:ident, $id:ty) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
        pub struct $name {
            pub id: $id,
            pub deadline_ms: u64,
        }
    };
}

timed_effect!(MobileMusicAuthorizationEffect, MobileMusicAuthorizationId);
timed_effect!(
    MobileMusicPlayerStateEffect,
    MobileMusicPlayerStateRequestId
);
timed_effect!(MobileMusicArtworkEffect, MobileMusicArtworkRequestId);
timed_effect!(MobileMusicArtworkRetryEffect, MobileMusicArtworkRetryId);
timed_effect!(MobileMusicTransportEffect, MobileMusicTransportRequestId);
timed_effect!(MobileMusicPlayHandoffEffect, MobileMusicPlayHandoffId);

macro_rules! boundary_id {
    ($ffi:ty, $rust:ty) => {
        impl From<$rust> for $ffi {
            fn from(value: $rust) -> Self {
                Self { value: value.raw() }
            }
        }
    };
}

boundary_id!(MobileMusicMonitorId, MonitorId);
boundary_id!(MobileMusicProviderSessionId, ProviderSessionId);
boundary_id!(MobileMusicAuthorizationId, AuthorizationId);
boundary_id!(MobileMusicConnectionAttemptId, ConnectionAttemptId);
boundary_id!(MobileMusicEstablishedConnectionId, EstablishedConnectionId);
boundary_id!(MobileMusicPlayerStateRequestId, PlayerStateRequestId);
boundary_id!(MobileMusicArtworkRequestId, ArtworkRequestId);
boundary_id!(MobileMusicArtworkRetryId, ArtworkRetryId);
boundary_id!(MobileMusicCommandFeedbackId, CommandFeedbackId);
boundary_id!(MobileMusicPlayHandoffId, PlayHandoffId);
boundary_id!(MobileMusicTransportRequestId, TransportRequestId);
boundary_id!(MobileMusicHistoryTransitionId, HistoryTransitionId);
boundary_id!(MobileMusicObservationRevision, ObservationRevision);

/// Provider facts considered by Rust when scheduling another monitor poll.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderWorkState {
    Active,
    RemotePolling,
    AuthorizationPending,
    CredentialsAvailable,
    RequiresUserAction,
    Unavailable,
}

/// Result of restoring the provider lifecycle to the foreground.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderMonitorResume {
    /// The scene was already active.
    AlreadyActive,
    /// No monitor intent was retained.
    NoRequest,
    /// Passive observation should restart.
    Restored,
}

/// Kind of authorization operation begun by the provider adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderAuthorizationKind {
    /// Explicit user authorization.
    Authorizing,
    /// Silent renewal of retained credentials.
    Renewing,
}

/// Classification of an authorization callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderAuthorizationMatch {
    /// Current explicit authorization.
    Authorizing,
    /// Current silent renewal.
    Renewing,
    /// Retired authorization callback.
    Stale,
}

/// Classification of a provider SDK callback generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderCallbackMatch {
    /// The callback belongs to the active provider object.
    Current,
    /// The callback belongs to a retired provider object.
    Stale,
}

/// Classification of a connection callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderConnectionCallback {
    /// The callback belongs to the current attempt or session.
    Accepted,
    /// The callback belongs to a retired attempt or session.
    Stale,
}

/// Admission state for bounded provider connection recovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicProviderConnectionAttemptAdmission {
    Started {
        effect: MobileMusicProviderConnectionAttemptEffect,
    },
    Pending,
    WaitingToRetry,
    Exhausted,
}

/// Result of acknowledging a transition after durable handling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicHistoryTransitionAcknowledgement {
    Acknowledged,
    Stale,
}

/// Scope that owns one provider transport request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicTransportOwner {
    /// Work owned by the logical provider session.
    Provider {
        provider_generation: MobileMusicProviderSessionId,
    },
    /// Work owned by one established provider connection.
    Connection {
        provider_generation: MobileMusicProviderSessionId,
        connection_id: MobileMusicEstablishedConnectionId,
    },
}

/// Result of ending a provider connection, including its owned work.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderConnectionEffect {
    /// Whether the connection callback was current.
    pub callback: MobileMusicProviderConnectionCallback,
    /// Transport request retired with the connection, when present.
    pub transport: MobileMusicTransportCompletion,
}

/// One connection attempt and transport retired when it replaced an owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderConnectionAttemptEffect {
    /// Identity for callbacks from this attempt.
    pub attempt_id: MobileMusicConnectionAttemptId,
    /// Transport request retired with the replaced attempt, when present.
    pub transport: MobileMusicTransportCompletion,
}

/// Classification of a player-state or artwork callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicRequestCompletion {
    /// The callback completed the current request.
    Accepted,
    /// The callback belongs to a completed or retired request.
    Stale,
}

/// Result of applying a player-state request deadline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicRequestExpiration {
    /// The matching request has not reached its deadline.
    Pending,
    /// The matching request reached its deadline and was retired.
    Expired,
    /// The deadline belonged to a completed or replaced request.
    Stale,
}

/// Terminal transport result supplied by the SDK boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicTransportOutcome {
    /// Provider accepted the command.
    Accepted,
    /// Provider rejected or failed the command.
    Failed,
    /// Provider did not call back before the deadline.
    TimedOut,
    /// Provider session ended before the callback.
    Cancelled,
}

/// State of a transport completion attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileMusicTransportCompletionState {
    /// Request remains pending.
    Pending,
    /// This transition completed the request.
    Finished,
    /// Request was already completed or retired.
    Stale,
}

/// Result of a transport callback, deadline, or cancellation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicTransportCompletion {
    /// Completion classification.
    pub state: MobileMusicTransportCompletionState,
    /// Completed request identity, only for `Finished`.
    pub request_id: Option<MobileMusicTransportRequestId>,
    /// Terminal outcome, only for `Finished`.
    pub outcome: Option<MobileMusicTransportOutcome>,
}

/// Work stopped when the app enters the background.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMusicProviderSuspension {
    /// Whether listening history must show an unknown observation interval.
    pub observation_gap: bool,
    /// Transport request the platform must resume as cancelled.
    pub cancelled_transport_request_id: Option<MobileMusicTransportRequestId>,
}

/// One thread-safe Rust owner shared by app scene and provider adapter code.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileMusicProviderLifecycle {
    inner: application::ProviderLifecycle,
    observation_owner: Arc<()>,
    observation_queue:
        Mutex<Arc<crate::music_observation_admission::MusicObservationAdmissionQueue>>,
}

impl MobileMusicProviderLifecycle {
    pub(crate) fn observation_queue(
        &self,
    ) -> Arc<crate::music_observation_admission::MusicObservationAdmissionQueue> {
        Arc::clone(
            &self
                .observation_queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    pub(crate) fn adopt_observation_queue(
        &self,
        queue: &Arc<crate::music_observation_admission::MusicObservationAdmissionQueue>,
    ) -> Result<(), MobileRideMapCoreErrorDto> {
        let mut current = self
            .observation_queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if Arc::ptr_eq(&current, queue) {
            return Ok(());
        }
        if Arc::strong_count(&current) != 1 || !current.is_unused() {
            return Err(MobileRideMapCoreErrorDto::InvalidMusicInput(
                "music observation owner has already admitted work".to_owned(),
            ));
        }
        *current = Arc::clone(queue);
        Ok(())
    }
}

#[uniffi::export]
impl MobileMusicProviderLifecycle {
    /// Creates an idle provider lifecycle.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Owns source admission before native asynchronous identity resolution.
    pub fn begin_music_observation(&self) -> Arc<crate::MobileMusicObservationRequest> {
        self.observation_queue()
            .admit_for_owner(&self.observation_owner)
    }

    /// Classifies within the ordered observation's authoritative ride context.
    ///
    /// # Errors
    /// Returns malformed or full pending music input without advancing a rejected baseline.
    pub fn observe_music_for_ride(
        &self,
        ride_id: Option<String>,
        snapshot: MobileMusicSnapshotDto,
        wall_clock_at_ms: u64,
        clock_uncertainty_ms: u64,
    ) -> Result<Option<MobileMusicObservationDecision>, MobileRideMapCoreErrorDto> {
        let snapshot = CoreMusicSnapshot::try_from(snapshot)?;
        self.inner
            .observe_for_ride(ride_id, snapshot, wall_clock_at_ms, clock_uncertainty_ms)
            .map(|decision| decision.as_ref().map(Self::project_observation))
            .map_err(|error| match error {
                application::ObserveRideError::PendingHistory => {
                    MobileRideMapCoreErrorDto::PendingMusicHistory
                }
                application::ObserveRideError::HistoryFull => {
                    MobileRideMapCoreErrorDto::MusicHistoryFull
                }
            })
    }

    /// Orders live player presentation independently of ride-history acceptance.
    ///
    /// # Errors
    /// Returns malformed observation or stale FIFO/provider ownership.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns arguments at the native boundary"
    )]
    pub fn observe_admitted_player(
        &self,
        lease: Arc<crate::MobileMusicObservationLease>,
        snapshot: MobileMusicSnapshotDto,
    ) -> Result<Option<MobileMusicSnapshotDto>, MobileRideMapCoreErrorDto> {
        lease.validate_provider_owner(&self.observation_owner)?;
        let snapshot = match CoreMusicSnapshot::try_from(snapshot) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                lease.classification_failed();
                return Err(error.into());
            }
        };
        self.observation_queue().with_ready(&lease, || {
            self.inner
                .observe_player(snapshot)
                .map(|snapshot| (&snapshot).into())
        })
    }

    /// Classifies and binds exact history payload under one FIFO lease.
    ///
    /// # Errors
    /// Returns stale ownership or typed observation/history admission failures.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns arguments at the native boundary"
    )]
    pub fn observe_admitted_music(
        &self,
        lease: Arc<crate::MobileMusicObservationLease>,
        recording: Option<crate::MobileRideMapRecordingTokenDto>,
        snapshot: MobileMusicSnapshotDto,
        wall_clock_at_ms: u64,
        clock_uncertainty_ms: u64,
    ) -> Result<Option<MobileMusicObservationDecision>, MobileRideMapCoreErrorDto> {
        lease.validate_provider_owner(&self.observation_owner)?;
        let ride_id = recording.as_ref().map(|token| token.ride_id.clone());
        self.observation_queue().observe(&lease, recording, || {
            let snapshot = CoreMusicSnapshot::try_from(snapshot)?;
            let decision = self
                .inner
                .observe_for_ride(ride_id, snapshot, wall_clock_at_ms, clock_uncertainty_ms)
                .map_err(|error| match error {
                    application::ObserveRideError::PendingHistory => {
                        MobileRideMapCoreErrorDto::PendingMusicHistory
                    }
                    application::ObserveRideError::HistoryFull => {
                        MobileRideMapCoreErrorDto::MusicHistoryFull
                    }
                })?;
            let transition = decision
                .as_ref()
                .and_then(|decision| decision.history_transition().cloned());
            let projected = decision.as_ref().map(Self::project_observation);
            Ok(projected.map(|projected| (projected, transition)))
        })
    }

    /// Begins one replaceable command-feedback presentation.
    #[must_use]
    pub fn begin_command_feedback(&self) -> Option<MobileMusicCommandFeedbackId> {
        self.inner.begin_command_feedback().map(Into::into)
    }

    /// Classifies a command completion without changing the visible request.
    #[must_use]
    pub fn classify_command_feedback(
        &self,
        id: MobileMusicCommandFeedbackId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .classify_command_feedback(CommandFeedbackId::from_raw(id.value))
            .into()
    }

    /// Dismisses only the matching visible command feedback.
    #[must_use]
    pub fn dismiss_command_feedback(
        &self,
        id: MobileMusicCommandFeedbackId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .dismiss_command_feedback(CommandFeedbackId::from_raw(id.value))
            .into()
    }

    /// Records provider monitoring intent.
    pub fn request_monitor(&self, request: MobileMusicProviderMonitorRequest) {
        self.inner.request_monitor(request.into());
    }

    /// Cancels monitoring and all provider work.
    #[must_use]
    pub fn cancel_monitor(&self) -> MobileMusicTransportCompletion {
        self.observation_queue()
            .retire_if(&self.observation_owner, || {
                (true, self.inner.cancel_monitor().into())
            })
    }

    /// Admits one foreground monitor task with a Rust-owned identity.
    #[must_use]
    pub fn begin_monitor(&self) -> Option<MobileMusicProviderMonitorEffect> {
        self.inner
            .begin_monitor()
            .map(|effect| MobileMusicProviderMonitorEffect {
                generation: effect.generation.into(),
                start: effect.start.into(),
            })
    }

    /// Classifies a monitor task without ending it.
    #[must_use]
    pub fn classify_monitor(
        &self,
        generation: MobileMusicMonitorId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .classify_monitor(MonitorId::from_raw(generation.value))
            .into()
    }

    /// Ends only the matching monitor task.
    #[must_use]
    pub fn finish_monitor(
        &self,
        generation: MobileMusicMonitorId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .finish_monitor(MonitorId::from_raw(generation.value))
            .into()
    }

    /// Schedules another poll only while Rust considers the monitor useful.
    #[must_use]
    pub fn next_monitor_poll(
        &self,
        generation: MobileMusicMonitorId,
        work_state: MobileMusicProviderWorkState,
        now_ms: u64,
    ) -> Option<MobileMusicMonitorPollEffect> {
        self.inner
            .next_monitor_poll(
                MonitorId::from_raw(generation.value),
                work_state.into(),
                now_ms,
            )
            .map(|effect| MobileMusicMonitorPollEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Whether provider work is allowed in the current scene.
    #[must_use]
    pub fn is_scene_active(&self) -> bool {
        self.inner.is_scene_active()
    }

    /// Suspends active provider work while retaining passive intent and in-flight authorization.
    #[must_use]
    pub fn suspend(&self) -> MobileMusicProviderSuspension {
        let suspension = self
            .observation_queue()
            .retire_if(&self.observation_owner, || (true, self.inner.suspend()));
        MobileMusicProviderSuspension {
            observation_gap: suspension.observation_gap,
            cancelled_transport_request_id: suspension
                .cancelled_transport_request_id
                .map(Into::into),
        }
    }

    /// Restores the foreground scene without granting authorization.
    #[must_use]
    pub fn resume(&self) -> MobileMusicProviderMonitorResume {
        self.inner.resume().into()
    }

    /// Begins a replaceable provider SDK object generation.
    #[must_use]
    pub fn begin_provider_session(&self) -> Option<MobileMusicProviderSessionId> {
        self.observation_queue()
            .retire_if(&self.observation_owner, || {
                let next = self.inner.begin_provider_session().map(Into::into);
                (next.is_some(), next)
            })
    }

    /// Invalidates command feedback when the provider session changes.
    pub fn invalidate_command_feedback(&self) {
        self.inner.invalidate_command_feedback();
    }

    /// Canonicalizes, orders, and classifies one provider observation.
    ///
    /// # Errors
    ///
    /// Returns [`MobileRideMapCoreErrorDto::InvalidMusicInput`] for malformed
    /// provider identity, position, or metadata.
    pub fn observe_music(
        &self,
        snapshot: MobileMusicSnapshotDto,
        wall_clock_at_ms: u64,
        clock_uncertainty_ms: u64,
    ) -> Result<Option<MobileMusicObservationDecision>, MobileRideMapCoreErrorDto> {
        let snapshot = CoreMusicSnapshot::try_from(snapshot)?;
        self.inner
            .observe(snapshot, wall_clock_at_ms, clock_uncertainty_ms)
            .map(|decision| decision.as_ref().map(Self::project_observation))
            .map_err(|error| match error {
                application::ObserveRideError::PendingHistory => {
                    MobileRideMapCoreErrorDto::PendingMusicHistory
                }
                application::ObserveRideError::HistoryFull => {
                    MobileRideMapCoreErrorDto::MusicHistoryFull
                }
            })
    }

    /// Removes only the matching transition after durable handling.
    #[must_use]
    pub fn acknowledge_history_transition(
        &self,
        id: MobileMusicHistoryTransitionId,
    ) -> MobileMusicHistoryTransitionAcknowledgement {
        self.inner
            .acknowledge_history_transition(HistoryTransitionId::from_raw(id.value))
            .into()
    }

    /// Drops observation and command correlation without creating a transition.
    pub fn reset_observation_correlation(&self) {
        self.observation_queue()
            .retire_if(&self.observation_owner, || {
                self.inner.reset_observation_correlation();
                (true, ())
            });
    }

    /// Starts a new history association from the next accepted observation.
    pub fn reset_observation_baselines(&self) {
        self.observation_queue()
            .retire_if(&self.observation_owner, || {
                self.inner.reset_observation_baselines();
                (true, ())
            });
    }

    /// Drops accepted command correlation while preserving provider observations.
    pub fn clear_pending_command_correlation(&self) {
        self.inner.clear_pending_command_correlation();
    }

    /// Classifies a provider callback without ending its generation.
    #[must_use]
    pub fn classify_provider_session(
        &self,
        id: MobileMusicProviderSessionId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .classify_provider_session(ProviderSessionId::from_raw(id.value))
            .into()
    }

    /// Ends the current provider generation and cancels its transport.
    #[must_use]
    pub fn retire_provider_session(
        &self,
        id: MobileMusicProviderSessionId,
    ) -> MobileMusicTransportCompletion {
        self.observation_queue()
            .retire_if(&self.observation_owner, || {
                let id = ProviderSessionId::from_raw(id.value);
                let current =
                    self.inner.classify_provider_session(id) == CallbackEpochMatch::Current;
                (current, self.inner.retire_provider_session(id).into())
            })
    }

    /// Begins one authorization transaction.
    #[must_use]
    pub fn begin_authorization_effect(
        &self,
        kind: MobileMusicProviderAuthorizationKind,
        now_ms: u64,
    ) -> Option<MobileMusicAuthorizationEffect> {
        let effect = self.inner.begin_authorization_effect(kind.into(), now_ms)?;
        Some(MobileMusicAuthorizationEffect {
            id: effect.id.into(),
            deadline_ms: effect.deadline.as_milliseconds(),
        })
    }

    /// Classifies a provider authorization callback.
    #[must_use]
    pub fn classify_authorization(
        &self,
        id: MobileMusicAuthorizationId,
    ) -> MobileMusicProviderAuthorizationMatch {
        self.inner
            .classify_authorization(AuthorizationId::from_raw(id.value))
            .into()
    }

    /// Finishes the current provider authorization callback exactly once.
    #[must_use]
    pub fn finish_authorization(
        &self,
        id: MobileMusicAuthorizationId,
    ) -> MobileMusicProviderAuthorizationMatch {
        self.inner
            .finish_authorization(AuthorizationId::from_raw(id.value))
            .into()
    }

    /// Explicitly retires provider authorization.
    pub fn invalidate_authorization(&self) {
        self.inner.invalidate_authorization();
    }

    /// Begins one bounded provider connection attempt.
    #[must_use]
    pub fn begin_connection_attempt(
        &self,
        now_ms: u64,
    ) -> MobileMusicProviderConnectionAttemptAdmission {
        self.inner.begin_connection_attempt(now_ms).into()
    }

    /// Classifies a connection or player callback without changing retry state.
    #[must_use]
    pub fn classify_connection(
        &self,
        id: MobileMusicConnectionAttemptId,
        now_ms: u64,
    ) -> MobileMusicProviderConnectionCallback {
        self.inner
            .classify_connection(ConnectionAttemptId::from_raw(id.value), now_ms)
            .into()
    }

    /// Accepts success only for the current connection attempt.
    #[must_use]
    pub fn connection_established(
        &self,
        id: MobileMusicConnectionAttemptId,
        now_ms: u64,
    ) -> Option<MobileMusicEstablishedConnectionId> {
        self.inner
            .connection_established(ConnectionAttemptId::from_raw(id.value), now_ms)
            .map(Into::into)
    }

    /// Accepts failure and returns the transport work retired with it.
    #[must_use]
    pub fn connection_failed_effect(
        &self,
        id: MobileMusicConnectionAttemptId,
        now_ms: u64,
    ) -> MobileMusicProviderConnectionEffect {
        self.inner
            .connection_failed_effect(ConnectionAttemptId::from_raw(id.value), now_ms)
            .into()
    }

    /// Retires a connection attempt that reported success after its deadline.
    #[must_use]
    pub fn connection_expired_effect(
        &self,
        id: MobileMusicConnectionAttemptId,
        now_ms: u64,
    ) -> MobileMusicProviderConnectionEffect {
        self.inner
            .connection_expired_effect(ConnectionAttemptId::from_raw(id.value), now_ms)
            .into()
    }

    /// Accepts disconnection and returns the transport work retired with it.
    #[must_use]
    pub fn connection_disconnected_effect(
        &self,
        id: MobileMusicConnectionAttemptId,
        now_ms: u64,
    ) -> MobileMusicProviderConnectionEffect {
        self.inner
            .connection_disconnected_effect(ConnectionAttemptId::from_raw(id.value), now_ms)
            .into()
    }

    /// Begins or replaces an expired player-state request.
    #[must_use]
    pub fn begin_player_state_request(
        &self,
        now_ms: u64,
    ) -> Option<MobileMusicPlayerStateRequestId> {
        self.inner
            .begin_player_state_request(now_ms)
            .map(Into::into)
    }

    /// Completes only the matching player-state request.
    #[must_use]
    pub fn complete_player_state_request(
        &self,
        id: MobileMusicPlayerStateRequestId,
        now_ms: u64,
    ) -> MobileMusicRequestCompletion {
        self.inner
            .complete_player_state_request(PlayerStateRequestId::from_raw(id.value), now_ms)
            .into()
    }

    /// Retires only the matching player-state request after its deadline.
    #[must_use]
    pub fn expire_player_state_request(
        &self,
        id: MobileMusicPlayerStateRequestId,
        now_ms: u64,
    ) -> MobileMusicRequestExpiration {
        self.inner
            .expire_player_state_request(PlayerStateRequestId::from_raw(id.value), now_ms)
            .into()
    }

    /// Completes a poll only when no newer push observation superseded it.
    #[must_use]
    pub fn complete_player_state_request_if_current(
        &self,
        id: MobileMusicPlayerStateRequestId,
        observation_revision: MobileMusicObservationRevision,
        now_ms: u64,
    ) -> MobileMusicRequestCompletion {
        self.inner
            .complete_player_state_request_if_current(
                PlayerStateRequestId::from_raw(id.value),
                ObservationRevision::from_raw(observation_revision.value),
                now_ms,
            )
            .into()
    }

    /// Returns the latest authoritative player observation revision.
    #[must_use]
    pub fn player_state_observation_revision(&self) -> MobileMusicObservationRevision {
        self.inner.player_state_observation_revision().into()
    }

    /// Refreshes the current player-state freshness window.
    pub fn mark_player_state_observed(&self, now_ms: u64) {
        self.inner.mark_player_state_observed(now_ms);
    }

    /// Whether the cached state exceeded the portable freshness deadline.
    #[must_use]
    pub fn is_player_state_stale(&self, now_ms: u64) -> bool {
        self.inner.is_player_state_stale(now_ms)
    }

    /// Begins one bounded artwork request.
    #[must_use]
    pub fn begin_artwork_effect(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        now_ms: u64,
    ) -> Option<MobileMusicArtworkEffect> {
        self.inner
            .begin_artwork_effect(
                ProviderSessionId::from_raw(provider_generation.value),
                now_ms,
            )
            .map(|effect| MobileMusicArtworkEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Completes only the matching artwork request.
    #[must_use]
    pub fn complete_artwork_request(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        id: MobileMusicArtworkRequestId,
    ) -> MobileMusicRequestCompletion {
        self.inner
            .complete_artwork_request(
                ProviderSessionId::from_raw(provider_generation.value),
                ArtworkRequestId::from_raw(id.value),
            )
            .into()
    }

    /// Starts a fresh artwork budget for a new item.
    pub fn reset_artwork(&self) {
        self.inner.reset_artwork();
    }

    /// Schedules another artwork attempt using a distinct Rust identity.
    #[must_use]
    pub fn begin_artwork_retry_effect(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        now_ms: u64,
    ) -> Option<MobileMusicArtworkRetryEffect> {
        self.inner
            .begin_artwork_retry_effect(
                ProviderSessionId::from_raw(provider_generation.value),
                now_ms,
            )
            .map(|effect| MobileMusicArtworkRetryEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Completes only the matching provider's current artwork retry delay.
    #[must_use]
    pub fn complete_artwork_retry(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        id: MobileMusicArtworkRetryId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .complete_artwork_retry(
                ProviderSessionId::from_raw(provider_generation.value),
                ArtworkRetryId::from_raw(id.value),
            )
            .into()
    }

    /// Begins one transport request for a provider or established connection.
    #[must_use]
    pub fn begin_transport_effect(
        &self,
        owner: MobileMusicTransportOwner,
        command: MobileMusicCommandDto,
        now_ms: u64,
    ) -> Option<MobileMusicTransportEffect> {
        self.inner
            .begin_transport_effect(owner.into(), command.into(), now_ms)
            .map(|effect| MobileMusicTransportEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Checks the current provider-reported capabilities in Rust and admits transport work
    /// through this same lifecycle owner. A native adapter must not dispatch when this refuses.
    #[must_use]
    pub fn begin_supported_transport_effect(
        &self,
        owner: MobileMusicTransportOwner,
        command: MobileMusicCommandDto,
        capabilities: MobileMusicCapabilitiesDto,
        now_ms: u64,
    ) -> Option<MobileMusicTransportEffect> {
        self.inner
            .begin_supported_transport_effect(
                owner.into(),
                command.into(),
                CoreMusicCapabilities::from(capabilities),
                now_ms,
            )
            .map(|effect| MobileMusicTransportEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Admits only explicit local app opening using the shared transport lifecycle.
    #[must_use]
    pub fn begin_soundcloud_command(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        command: MobileMusicCommandDto,
        now_ms: u64,
    ) -> MobileSoundCloudCommandAdmission {
        match self.inner.begin_soundcloud_command(
            ProviderSessionId::from_raw(provider_generation.value),
            command.into(),
            now_ms,
        ) {
            application::SoundCloudCommandAdmission::Refused => {
                MobileSoundCloudCommandAdmission::Refused
            }
            application::SoundCloudCommandAdmission::Unavailable => {
                MobileSoundCloudCommandAdmission::Unavailable
            }
            application::SoundCloudCommandAdmission::Handoff { url, effect } => {
                MobileSoundCloudCommandAdmission::Handoff {
                    url,
                    effect: MobileMusicTransportEffect {
                        id: effect.id.into(),
                        deadline_ms: effect.deadline.as_milliseconds(),
                    },
                }
            }
        }
    }

    /// Begins playback confirmation for a command dispatched by an app handoff.
    pub fn begin_play_handoff(&self, now_ms: u64) -> Option<MobileMusicPlayHandoffEffect> {
        self.inner
            .begin_play_handoff(now_ms)
            .map(|effect| MobileMusicPlayHandoffEffect {
                id: effect.id.into(),
                deadline_ms: effect.deadline.as_milliseconds(),
            })
    }

    /// Confirms playback from fresh provider state, independently of connection status.
    pub fn observe_play_handoff(
        &self,
        id: MobileMusicPlayHandoffId,
        state: MobileMusicPlaybackStateDto,
        observed_at_ms: u64,
    ) -> Option<MobileMusicTransportOutcome> {
        self.inner
            .observe_play_handoff(
                PlayHandoffId::from_raw(id.value),
                state.into(),
                observed_at_ms,
            )
            .map(Into::into)
    }

    /// Expires an unconfirmed handoff at the Rust deadline.
    pub fn expire_play_handoff(
        &self,
        id: MobileMusicPlayHandoffId,
        now_ms: u64,
    ) -> Option<MobileMusicTransportOutcome> {
        self.inner
            .expire_play_handoff(PlayHandoffId::from_raw(id.value), now_ms)
            .map(Into::into)
    }

    /// Retires rejected and cancelled handoffs once.
    pub fn finish_play_handoff(
        &self,
        id: MobileMusicPlayHandoffId,
    ) -> MobileMusicProviderCallbackMatch {
        self.inner
            .finish_play_handoff(PlayHandoffId::from_raw(id.value))
            .into()
    }

    /// Finishes the matching transport request exactly once.
    #[must_use]
    pub fn finish_transport(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        request_id: MobileMusicTransportRequestId,
        outcome: MobileMusicTransportOutcome,
    ) -> MobileMusicTransportCompletion {
        self.inner
            .finish_transport(
                ProviderSessionId::from_raw(provider_generation.value),
                TransportRequestId::from_raw(request_id.value),
                outcome.into(),
            )
            .into()
    }

    /// Applies the portable transport timeout deadline.
    #[must_use]
    pub fn expire_transport(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        now_ms: u64,
    ) -> MobileMusicTransportCompletion {
        self.inner
            .expire_transport(
                ProviderSessionId::from_raw(provider_generation.value),
                now_ms,
            )
            .into()
    }

    /// Cancels the pending transport request, if any.
    #[must_use]
    pub fn cancel_transport(
        &self,
        provider_generation: MobileMusicProviderSessionId,
        request_id: MobileMusicTransportRequestId,
    ) -> MobileMusicTransportCompletion {
        self.inner
            .cancel_transport(
                ProviderSessionId::from_raw(provider_generation.value),
                TransportRequestId::from_raw(request_id.value),
            )
            .into()
    }
}

impl MobileMusicProviderLifecycle {
    pub(crate) fn retire_closed_history(
        &self,
        lease: &crate::MobileMusicObservationLease,
        current_ride_id: Option<&str>,
        current_closed: bool,
    ) -> Result<Option<crate::MobileMusicHistoryTerminalFailure>, MobileRideMapCoreErrorDto> {
        lease.validate_provider_owner(&self.observation_owner)?;
        self.observation_queue().with_ready(lease, || {
            let retired = self
                .inner
                .retire_closed_history(current_ride_id, current_closed)?;
            let transitions = retired
                .transitions
                .into_iter()
                .map(|pending| crate::MobileMusicUnsettledHistoryTransition {
                    id: pending.id.into(),
                    snapshot: (&pending.snapshot).into(),
                    kind: match pending.kind {
                        cutout_music::MusicUnsettledHistoryKind::Confirmed(kind) => {
                            crate::MobileMusicUnsettledHistoryKind::Confirmed { kind: kind.into() }
                        }
                        cutout_music::MusicUnsettledHistoryKind::AwaitingSkip {
                            transport_id,
                            rejected_kind,
                        } => crate::MobileMusicUnsettledHistoryKind::AwaitingSkip {
                            transport_id: transport_id.raw(),
                            rejected_kind: rejected_kind.map(Into::into),
                        },
                    },
                    wall_clock_at_ms: pending.timing.wall_clock_at().as_milliseconds(),
                    clock_uncertainty_ms: pending.timing.clock_uncertainty_milliseconds(),
                })
                .collect::<Vec<_>>();
            (!transitions.is_empty()).then_some(crate::MobileMusicHistoryTerminalFailure {
                ride_id: retired.ride_id,
                transitions,
            })
        })
    }

    fn project_observation(
        decision: &cutout_music::MusicObservationDecision,
    ) -> MobileMusicObservationDecision {
        MobileMusicObservationDecision {
            snapshot: decision.snapshot().into(),
            history_transition: decision.history_transition().map(|transition| {
                MobileMusicHistoryTransition {
                    id: transition.id().into(),
                    snapshot: transition.snapshot().into(),
                    kind: transition.kind().into(),
                    wall_clock_at_ms: transition.timing().wall_clock_at().as_milliseconds(),
                    clock_uncertainty_ms: transition.timing().clock_uncertainty_milliseconds(),
                }
            }),
        }
    }
}

impl From<MobileMusicProviderMonitorRequest> for MusicMonitorRequest {
    fn from(value: MobileMusicProviderMonitorRequest) -> Self {
        match value {
            MobileMusicProviderMonitorRequest::Observe => Self::Observe,
            MobileMusicProviderMonitorRequest::Authorize => Self::Authorize,
        }
    }
}

impl From<MusicMonitorStart> for MobileMusicProviderMonitorStart {
    fn from(value: MusicMonitorStart) -> Self {
        match value {
            MusicMonitorStart::Observe => Self::Observe,
            MusicMonitorStart::Authorize => Self::Authorize,
        }
    }
}

impl From<MobileMusicProviderWorkState> for MusicProviderWorkState {
    fn from(value: MobileMusicProviderWorkState) -> Self {
        match value {
            MobileMusicProviderWorkState::Active => Self::Active,
            MobileMusicProviderWorkState::RemotePolling => Self::RemotePolling,
            MobileMusicProviderWorkState::AuthorizationPending => Self::AuthorizationPending,
            MobileMusicProviderWorkState::CredentialsAvailable => Self::CredentialsAvailable,
            MobileMusicProviderWorkState::RequiresUserAction => Self::RequiresUserAction,
            MobileMusicProviderWorkState::Unavailable => Self::Unavailable,
        }
    }
}

impl From<MusicMonitorResume> for MobileMusicProviderMonitorResume {
    fn from(value: MusicMonitorResume) -> Self {
        match value {
            MusicMonitorResume::AlreadyActive => Self::AlreadyActive,
            MusicMonitorResume::NoRequest => Self::NoRequest,
            MusicMonitorResume::Restored => Self::Restored,
        }
    }
}

impl From<MobileMusicProviderAuthorizationKind> for AuthorizationTransactionKind {
    fn from(value: MobileMusicProviderAuthorizationKind) -> Self {
        match value {
            MobileMusicProviderAuthorizationKind::Authorizing => Self::Authorizing,
            MobileMusicProviderAuthorizationKind::Renewing => Self::Renewing,
        }
    }
}

impl From<AuthorizationTransactionMatch> for MobileMusicProviderAuthorizationMatch {
    fn from(value: AuthorizationTransactionMatch) -> Self {
        match value {
            AuthorizationTransactionMatch::Authorizing => Self::Authorizing,
            AuthorizationTransactionMatch::Renewing => Self::Renewing,
            AuthorizationTransactionMatch::Stale => Self::Stale,
        }
    }
}

impl From<CallbackEpochMatch> for MobileMusicProviderCallbackMatch {
    fn from(value: CallbackEpochMatch) -> Self {
        match value {
            CallbackEpochMatch::Current => Self::Current,
            CallbackEpochMatch::Stale => Self::Stale,
        }
    }
}

impl From<MusicConnectionCallback> for MobileMusicProviderConnectionCallback {
    fn from(value: MusicConnectionCallback) -> Self {
        match value {
            MusicConnectionCallback::Accepted => Self::Accepted,
            MusicConnectionCallback::Stale => Self::Stale,
        }
    }
}

impl From<MobileMusicTransportOwner> for MusicTransportOwner {
    fn from(value: MobileMusicTransportOwner) -> Self {
        match value {
            MobileMusicTransportOwner::Provider {
                provider_generation,
            } => Self::Provider(ProviderSessionId::from_raw(provider_generation.value)),
            MobileMusicTransportOwner::Connection {
                provider_generation,
                connection_id,
            } => Self::Connection {
                provider_generation: ProviderSessionId::from_raw(provider_generation.value),
                connection_id: EstablishedConnectionId::from_raw(connection_id.value),
            },
        }
    }
}

impl From<MusicConnectionEffect> for MobileMusicProviderConnectionEffect {
    fn from(value: MusicConnectionEffect) -> Self {
        Self {
            callback: value.callback.into(),
            transport: value.transport.into(),
        }
    }
}

impl From<MusicConnectionAttemptAdmission> for MobileMusicProviderConnectionAttemptAdmission {
    fn from(value: MusicConnectionAttemptAdmission) -> Self {
        match value {
            MusicConnectionAttemptAdmission::Started(effect) => Self::Started {
                effect: effect.into(),
            },
            MusicConnectionAttemptAdmission::Pending => Self::Pending,
            MusicConnectionAttemptAdmission::WaitingToRetry => Self::WaitingToRetry,
            MusicConnectionAttemptAdmission::Exhausted => Self::Exhausted,
        }
    }
}

impl From<MusicHistoryTransitionAcknowledgement> for MobileMusicHistoryTransitionAcknowledgement {
    fn from(value: MusicHistoryTransitionAcknowledgement) -> Self {
        match value {
            MusicHistoryTransitionAcknowledgement::Acknowledged => Self::Acknowledged,
            MusicHistoryTransitionAcknowledgement::Stale => Self::Stale,
        }
    }
}

impl From<MusicConnectionAttemptEffect> for MobileMusicProviderConnectionAttemptEffect {
    fn from(value: MusicConnectionAttemptEffect) -> Self {
        Self {
            attempt_id: value.attempt_id.into(),
            transport: value.transport.into(),
        }
    }
}

impl From<MusicPlayerRequestCompletion> for MobileMusicRequestCompletion {
    fn from(value: MusicPlayerRequestCompletion) -> Self {
        match value {
            MusicPlayerRequestCompletion::Accepted => Self::Accepted,
            MusicPlayerRequestCompletion::Stale => Self::Stale,
        }
    }
}

impl From<MusicPlayerRequestExpiration> for MobileMusicRequestExpiration {
    fn from(value: MusicPlayerRequestExpiration) -> Self {
        match value {
            MusicPlayerRequestExpiration::Pending => Self::Pending,
            MusicPlayerRequestExpiration::Expired => Self::Expired,
            MusicPlayerRequestExpiration::Stale => Self::Stale,
        }
    }
}

impl From<MobileMusicTransportOutcome> for MusicTransportOutcome {
    fn from(value: MobileMusicTransportOutcome) -> Self {
        match value {
            MobileMusicTransportOutcome::Accepted => Self::Accepted,
            MobileMusicTransportOutcome::Failed => Self::Failed,
            MobileMusicTransportOutcome::TimedOut => Self::TimedOut,
            MobileMusicTransportOutcome::Cancelled => Self::Cancelled,
        }
    }
}

impl From<MusicTransportOutcome> for MobileMusicTransportOutcome {
    fn from(value: MusicTransportOutcome) -> Self {
        match value {
            MusicTransportOutcome::Accepted => Self::Accepted,
            MusicTransportOutcome::Failed => Self::Failed,
            MusicTransportOutcome::TimedOut => Self::TimedOut,
            MusicTransportOutcome::Cancelled => Self::Cancelled,
        }
    }
}

impl From<MusicTransportCompletion> for MobileMusicTransportCompletion {
    fn from(value: MusicTransportCompletion) -> Self {
        match value {
            MusicTransportCompletion::Pending => Self {
                state: MobileMusicTransportCompletionState::Pending,
                request_id: None,
                outcome: None,
            },
            MusicTransportCompletion::Finished {
                request_id,
                outcome,
            } => Self {
                state: MobileMusicTransportCompletionState::Finished,
                request_id: Some(request_id.into()),
                outcome: Some(outcome.into()),
            },
            MusicTransportCompletion::Stale => Self {
                state: MobileMusicTransportCompletionState::Stale,
                request_id: None,
                outcome: None,
            },
        }
    }
}

fn mobile_capabilities(capabilities: CoreMusicCapabilities) -> MobileMusicCapabilitiesDto {
    MobileMusicCapabilitiesDto {
        previous: capabilities.supports(CoreMusicCommand::Previous),
        play: capabilities.supports(CoreMusicCommand::Play),
        pause: capabilities.supports(CoreMusicCommand::Pause),
        next: capabilities.supports(CoreMusicCommand::Next),
        open_provider: capabilities.supports(CoreMusicCommand::OpenProvider),
    }
}

fn apply_stale_projection(
    mut snapshot: MobileMusicSnapshotDto,
    observed_at_ms: u64,
) -> MobileMusicSnapshotDto {
    snapshot.state = MobileMusicPlaybackStateDto::Stale;
    snapshot.observed_at_ms =
        cutout_music::advance_observed_at(snapshot.observed_at_ms, observed_at_ms);
    snapshot.capabilities = mobile_capabilities(cutout_music::stale_observation_capabilities(
        snapshot.provider.into(),
        snapshot.capabilities.open_provider,
    ));
    snapshot
}

/// Projects a retained observation as stale.
///
/// The clock, capability, and state rules live in `cutout-music`. An invalid
/// boundary record still receives that same clock and capability projection.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns the boundary record"
)]
pub fn music_stale_projection(
    snapshot: MobileMusicSnapshotDto,
    observed_at_ms: u64,
) -> MobileMusicSnapshotDto {
    match CoreMusicSnapshot::try_from(snapshot.clone()) {
        Ok(parsed) => MobileMusicSnapshotDto::from(
            &parsed.stale_projection(MonotonicTimestamp::new(observed_at_ms)),
        ),
        Err(_) => apply_stale_projection(snapshot, observed_at_ms),
    }
}

/// Disconnected observation for an app that has left the foreground.
///
/// Returns nothing when the item is invalid or the provider cannot carry a
/// disconnected observation. The caller then skips submission.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns the boundary record"
)]
pub fn music_observation_gap_snapshot(
    provider: MobileMusicProviderDto,
    item: Option<MobileMusicItemDto>,
    observed_at_ms: u64,
) -> Option<MobileMusicSnapshotDto> {
    let item = match item.map(|item| CoreMusicItem::new(item.identifier, item.title, item.artist)) {
        Some(Ok(item)) => Some(item),
        Some(Err(_)) => return None,
        None => None,
    };
    cutout_music::observation_gap_snapshot(
        provider.into(),
        item,
        MonotonicTimestamp::new(observed_at_ms),
    )
    .ok()
    .map(|snapshot| MobileMusicSnapshotDto::from(&snapshot))
}

/// Whether Spotify may expose Play so the listener can reconnect.
#[uniffi::export]
#[must_use]
pub fn spotify_reconnect_grants_play(
    state: MobileMusicPlaybackStateDto,
    can_reconnect: bool,
) -> bool {
    cutout_music::spotify_reconnect_grants_play(state.into(), can_reconnect)
}

/// Apple Music transport capabilities for item presence and playback state.
#[uniffi::export]
#[must_use]
pub fn apple_music_transport_capabilities(
    item_present: bool,
    state: MobileMusicPlaybackStateDto,
) -> MobileMusicCapabilitiesDto {
    mobile_capabilities(cutout_music::apple_music_transport_capabilities(
        item_present,
        state.into(),
    ))
}

/// Maps an Android `PlaybackState` integer onto the shared playback state.
#[uniffi::export]
#[must_use]
pub fn android_media_playback_state(state: i32) -> MobileMusicPlaybackStateDto {
    cutout_music::android_media_playback_state(state).into()
}

#[cfg(test)]
mod tests {
    use super::{
        MobileMusicProviderAuthorizationKind, MobileMusicProviderAuthorizationMatch,
        MobileMusicProviderCallbackMatch, MobileMusicProviderConnectionAttemptAdmission,
        MobileMusicProviderConnectionCallback, MobileMusicProviderLifecycle,
        MobileMusicProviderMonitorRequest, MobileMusicProviderMonitorResume,
        MobileMusicProviderMonitorStart, MobileMusicRequestExpiration,
        MobileMusicTransportCompletionState, MobileMusicTransportOutcome,
        MobileMusicTransportOwner,
    };
    use crate::{MobileMusicCapabilitiesDto, MobileMusicCommandDto};

    #[test]
    fn rust_refuses_transport_when_native_session_does_not_advertise_action() {
        let lifecycle = MobileMusicProviderLifecycle::new();
        let provider = lifecycle
            .begin_provider_session()
            .expect("provider session");
        let owner = MobileMusicTransportOwner::Provider {
            provider_generation: provider,
        };
        let no_actions = MobileMusicCapabilitiesDto {
            previous: false,
            play: false,
            pause: false,
            next: false,
            open_provider: false,
        };
        assert!(lifecycle
            .begin_supported_transport_effect(
                owner,
                MobileMusicCommandDto::Play,
                no_actions,
                1,
            )
            .is_none());
        let play_only = MobileMusicCapabilitiesDto {
            play: true,
            ..no_actions
        };
        assert!(
            lifecycle
                .begin_supported_transport_effect(owner, MobileMusicCommandDto::Play, play_only, 2,)
                .is_some()
        );
        assert!(lifecycle
            .begin_supported_transport_effect(
                owner,
                MobileMusicCommandDto::Pause,
                play_only,
                3,
            )
            .is_none());
    }

    #[test]
    fn binding_projects_one_shared_lifecycle() {
        let lifecycle = MobileMusicProviderLifecycle::new();
        lifecycle.request_monitor(MobileMusicProviderMonitorRequest::Authorize);
        let monitor = lifecycle.begin_monitor().expect("monitor effect");
        assert_eq!(monitor.start, MobileMusicProviderMonitorStart::Authorize);
        assert_eq!(
            lifecycle.classify_monitor(monitor.generation),
            MobileMusicProviderCallbackMatch::Current
        );
        let authorization = lifecycle
            .begin_authorization_effect(MobileMusicProviderAuthorizationKind::Authorizing, 0)
            .expect("authorization effect");
        let provider = lifecycle
            .begin_provider_session()
            .expect("provider session");
        let transport = lifecycle
            .begin_transport_effect(
                MobileMusicTransportOwner::Provider {
                    provider_generation: provider,
                },
                MobileMusicCommandDto::Play,
                100,
            )
            .expect("transport");

        let suspension = lifecycle.suspend();
        assert!(suspension.observation_gap);
        assert_eq!(
            suspension.cancelled_transport_request_id,
            Some(transport.id)
        );
        assert_eq!(
            lifecycle.classify_provider_session(provider),
            MobileMusicProviderCallbackMatch::Stale
        );
        assert_eq!(
            lifecycle.finish_authorization(authorization.id),
            MobileMusicProviderAuthorizationMatch::Authorizing
        );
        assert_eq!(
            lifecycle.resume(),
            MobileMusicProviderMonitorResume::Restored
        );
        assert_eq!(
            lifecycle.classify_monitor(monitor.generation),
            MobileMusicProviderCallbackMatch::Stale
        );
        assert_eq!(
            lifecycle
                .finish_transport(
                    provider,
                    transport.id,
                    MobileMusicTransportOutcome::Accepted,
                )
                .state,
            MobileMusicTransportCompletionState::Stale
        );
    }

    #[test]
    fn binding_projects_connection_end_with_owned_transport_cancellation() {
        let lifecycle = MobileMusicProviderLifecycle::new();
        let provider = lifecycle
            .begin_provider_session()
            .expect("provider session");
        let MobileMusicProviderConnectionAttemptAdmission::Started { effect } =
            lifecycle.begin_connection_attempt(0)
        else {
            panic!("expected connection attempt");
        };
        let attempt = effect.attempt_id;
        let connection = lifecycle
            .connection_established(attempt, 0)
            .expect("established connection");
        let transport = lifecycle
            .begin_transport_effect(
                MobileMusicTransportOwner::Connection {
                    provider_generation: provider,
                    connection_id: connection,
                },
                MobileMusicCommandDto::Play,
                0,
            )
            .expect("transport");

        let ended = lifecycle.connection_failed_effect(attempt, 100);
        assert_eq!(
            ended.callback,
            MobileMusicProviderConnectionCallback::Accepted
        );
        assert_eq!(
            ended.transport.state,
            MobileMusicTransportCompletionState::Finished
        );
        assert_eq!(ended.transport.request_id, Some(transport.id));
        assert_eq!(
            ended.transport.outcome,
            Some(MobileMusicTransportOutcome::Cancelled)
        );
    }

    #[test]
    fn binding_distinguishes_current_expiry_from_a_stale_deadline() {
        let lifecycle = MobileMusicProviderLifecycle::new();
        let request = lifecycle
            .begin_player_state_request(1_000)
            .expect("player request");

        assert_eq!(
            lifecycle.expire_player_state_request(request, 10_999),
            MobileMusicRequestExpiration::Pending
        );
        assert_eq!(
            lifecycle.expire_player_state_request(request, 11_000),
            MobileMusicRequestExpiration::Expired
        );
        assert_eq!(
            lifecycle.expire_player_state_request(request, 11_001),
            MobileMusicRequestExpiration::Stale
        );
    }

    #[test]
    fn exported_projection_follows_the_shared_music_policy() {
        use crate::{
            MobileMusicCapabilitiesDto, MobileMusicItemDto, MobileMusicPlaybackStateDto,
            MobileMusicProviderDto, MobileMusicSnapshotDto,
        };

        let gap = super::music_observation_gap_snapshot(
            MobileMusicProviderDto::AppleMusic,
            Some(MobileMusicItemDto {
                identifier: "track".to_owned(),
                title: Some("Song".to_owned()),
                artist: None,
            }),
            42,
        )
        .expect("gap");
        assert_eq!(gap.session_id, "music-observation-gap");
        assert_eq!(gap.state, MobileMusicPlaybackStateDto::Disconnected);
        assert_eq!(gap.observed_at_ms, 42);
        assert_eq!(gap.position_milliseconds, None);
        assert_eq!(gap.duration_milliseconds, None);
        assert_eq!(gap.item.expect("retained item").identifier, "track");
        assert!(gap.capabilities.open_provider);
        assert!(!gap.capabilities.play);
        assert!(!gap.capabilities.previous);
        assert!(
            super::music_observation_gap_snapshot(MobileMusicProviderDto::SoundCloud, None, 1)
                .is_none()
        );
        assert!(
            super::music_observation_gap_snapshot(
                MobileMusicProviderDto::AppleMusic,
                Some(MobileMusicItemDto {
                    identifier: " ".to_owned(),
                    title: None,
                    artist: None,
                }),
                1,
            )
            .is_none()
        );

        let stale = super::music_stale_projection(
            MobileMusicSnapshotDto {
                provider: MobileMusicProviderDto::Spotify,
                session_id: "session".to_owned(),
                state: MobileMusicPlaybackStateDto::Playing,
                item: None,
                position_milliseconds: Some(10),
                duration_milliseconds: Some(100),
                observed_at_ms: 10,
                capabilities: MobileMusicCapabilitiesDto {
                    previous: true,
                    play: false,
                    pause: true,
                    next: true,
                    open_provider: true,
                },
            },
            10,
        );
        assert_eq!(stale.state, MobileMusicPlaybackStateDto::Stale);
        assert_eq!(stale.observed_at_ms, 11);
        assert_eq!(stale.position_milliseconds, Some(10));
        assert!(stale.capabilities.play);
        assert!(stale.capabilities.open_provider);
        assert!(!stale.capabilities.pause);
        assert!(!stale.capabilities.previous);
        assert!(!stale.capabilities.next);

        let invalid = super::music_stale_projection(
            MobileMusicSnapshotDto {
                provider: MobileMusicProviderDto::Spotify,
                session_id: " ".to_owned(),
                state: MobileMusicPlaybackStateDto::Playing,
                item: None,
                position_milliseconds: None,
                duration_milliseconds: None,
                observed_at_ms: u64::MAX,
                capabilities: MobileMusicCapabilitiesDto {
                    previous: true,
                    play: true,
                    pause: true,
                    next: true,
                    open_provider: true,
                },
            },
            5,
        );
        assert_eq!(invalid.session_id, " ");
        assert_eq!(invalid.state, MobileMusicPlaybackStateDto::Stale);
        assert_eq!(invalid.observed_at_ms, u64::MAX);
        assert!(invalid.capabilities.play);
        assert!(invalid.capabilities.open_provider);
        assert!(!invalid.capabilities.previous);
        assert!(!invalid.capabilities.pause);
        assert!(!invalid.capabilities.next);
    }

    #[test]
    fn exported_transport_rules_follow_the_shared_music_policy() {
        use crate::MobileMusicPlaybackStateDto;

        let apple =
            super::apple_music_transport_capabilities(true, MobileMusicPlaybackStateDto::Paused);
        assert!(apple.previous && apple.next && apple.play && apple.open_provider);
        assert!(!apple.pause);
        assert_eq!(
            super::android_media_playback_state(3),
            MobileMusicPlaybackStateDto::Playing
        );
        assert_eq!(
            super::android_media_playback_state(0),
            MobileMusicPlaybackStateDto::Stopped
        );
        assert!(super::spotify_reconnect_grants_play(
            MobileMusicPlaybackStateDto::Unavailable,
            true
        ));
        assert!(!super::spotify_reconnect_grants_play(
            MobileMusicPlaybackStateDto::Paused,
            true
        ));
    }

    #[test]
    fn music_preference_storage_preserves_defaults_and_unknown_values() {
        use crate::{MobileMusicHistoryPolicyDto, MobileMusicProviderDto};

        let unset = super::music_preferences_from_storage(None, None);
        assert_eq!(unset.provider, MobileMusicProviderDto::AppleMusic);
        assert_eq!(unset.history_policy, MobileMusicHistoryPolicyDto::Disabled);
        assert_eq!(unset.migrated_provider_key, None);
        assert_eq!(unset.migrated_history_policy_key, None);

        for provider in [
            MobileMusicProviderDto::AppleMusic,
            MobileMusicProviderDto::Spotify,
            MobileMusicProviderDto::SoundCloud,
        ] {
            let key = super::music_provider_profile(provider).storage_key;
            assert_eq!(super::music_provider_from_storage(Some(key)), provider);
        }

        for policy in [
            MobileMusicHistoryPolicyDto::Disabled,
            MobileMusicHistoryPolicyDto::OpaqueItem,
            MobileMusicHistoryPolicyDto::HumanReadable,
        ] {
            let key = super::music_history_policy_storage_key(policy);
            assert_eq!(
                super::music_history_policy_from_storage(Some(key.clone())),
                policy
            );
            let decoded =
                super::music_preferences_from_storage(Some("spotify".to_owned()), Some(key));
            assert_eq!(decoded.provider, MobileMusicProviderDto::Spotify);
            assert_eq!(decoded.history_policy, policy);
            assert_eq!(decoded.migrated_provider_key, None);
            assert_eq!(decoded.migrated_history_policy_key, None);
        }

        for unknown in [
            "",
            " ",
            "SPOTIFY",
            "opaque-item",
            "human-readable",
            "HUMAN_READABLE",
            "deleted",
            "future_value",
        ] {
            let decoded = super::music_preferences_from_storage(
                Some(unknown.to_owned()),
                Some(unknown.to_owned()),
            );
            assert_eq!(decoded.provider, MobileMusicProviderDto::AppleMusic);
            assert_eq!(
                decoded.history_policy,
                MobileMusicHistoryPolicyDto::Disabled
            );
            assert_eq!(decoded.migrated_provider_key, None);
            assert_eq!(decoded.migrated_history_policy_key, None);
        }
    }

    #[test]
    fn history_policy_owner_imports_once_and_keeps_newer_request_after_stale_completion() {
        use crate::{
            MobileMusicHistoryPolicyCommitStatus, MobileMusicHistoryPolicyDto as Policy,
            MobileMusicHistoryPolicyOwner, open_ride_database,
        };
        let path = std::env::temp_dir().join(format!(
            "cutout-music-policy-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        let database = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
        let owner =
            MobileMusicHistoryPolicyOwner::new(database.clone(), Some("opaque_item".into()))
                .unwrap();
        assert_eq!(owner.snapshot().policy, Policy::OpaqueItem);
        assert!(owner.snapshot().initialized);

        let legacy_retry =
            MobileMusicHistoryPolicyOwner::new(database.clone(), Some("human_readable".into()))
                .unwrap();
        assert_eq!(legacy_retry.snapshot().policy, Policy::OpaqueItem);

        let older = owner.begin_update(Policy::Disabled);
        let newer = owner.begin_update(Policy::HumanReadable);
        assert!(newer.revision > older.revision);
        let failed_old =
            owner.reconcile_failure(older.request_id, "forced old-write failure".into());
        assert_eq!(failed_old, MobileMusicHistoryPolicyCommitStatus::Superseded);
        assert_eq!(owner.state.lock().unwrap().pending.unwrap().request, newer);
        let stale = owner.commit_update(older.request_id);
        assert_eq!(
            stale.status,
            MobileMusicHistoryPolicyCommitStatus::Superseded
        );
        assert_eq!(stale.current.policy, Policy::OpaqueItem);

        let committed = owner.commit_update(newer.request_id);
        assert_eq!(
            committed.status,
            MobileMusicHistoryPolicyCommitStatus::Committed
        );
        assert_eq!(committed.current.policy, Policy::HumanReadable);
        drop(legacy_retry);
        drop(owner);
        drop(database);

        let reopened = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
        let persisted = MobileMusicHistoryPolicyOwner::new(reopened, None).unwrap();
        assert_eq!(persisted.snapshot().policy, Policy::HumanReadable);
        assert!(persisted.snapshot().revision > 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn monitoring_and_compact_player_preferences_have_shared_safe_defaults() {
        assert!(!super::music_monitoring_enabled_from_storage(None));
        assert!(super::music_monitoring_enabled_from_storage(Some(true)));
        assert!(!super::music_monitoring_enabled_from_storage(Some(false)));

        assert!(!super::music_compact_player_hidden_from_storage(None));
        assert!(super::music_compact_player_hidden_from_storage(Some(true)));
        assert!(!super::music_compact_player_hidden_from_storage(Some(
            false
        )));

        // Android's legacy boolean stores opt-out; absent keeps prior behavior
        // and allows Spotify monitoring.
        assert!(!super::music_spotify_monitoring_opt_out_from_storage(None));
        assert!(super::music_spotify_monitoring_opt_out_from_storage(Some(
            true
        )));
        assert!(!super::music_spotify_monitoring_opt_out_from_storage(Some(
            false
        )));
    }

    #[test]
    fn database_owns_selected_provider_with_one_time_legacy_import_and_unknown_preservation() {
        use crate::{
            MobileMusicProviderDto, MobileMusicProviderPreferenceDto, open_ride_database,
            tests::RIDE_DATABASE_TEST_LOCK,
        };
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!(
            "cutout-music-provider-pref-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        {
            let database = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
            assert_eq!(
                database.music_selected_provider().unwrap(),
                MobileMusicProviderDto::AppleMusic
            );
            assert_eq!(
                database.resolve_music_selected_provider(None).unwrap(),
                MobileMusicProviderPreferenceDto {
                    provider: MobileMusicProviderDto::AppleMusic,
                    clear_legacy_key: false,
                }
            );
            assert_eq!(
                database
                    .resolve_music_selected_provider(Some("future_provider".to_owned()))
                    .unwrap(),
                MobileMusicProviderPreferenceDto {
                    provider: MobileMusicProviderDto::AppleMusic,
                    clear_legacy_key: true,
                }
            );
            // Already initialized raw unknown key blocks a second legacy import.
            assert_eq!(
                database
                    .resolve_music_selected_provider(Some("spotify".to_owned()))
                    .unwrap(),
                MobileMusicProviderPreferenceDto {
                    provider: MobileMusicProviderDto::AppleMusic,
                    clear_legacy_key: true,
                }
            );
            assert_eq!(
                database.inner.music_selected_provider().unwrap().as_deref(),
                Some("future_provider")
            );
            assert_eq!(
                database
                    .save_music_selected_provider(MobileMusicProviderDto::SoundCloud)
                    .unwrap(),
                MobileMusicProviderDto::SoundCloud
            );
            assert_eq!(
                database
                    .resolve_music_selected_provider(Some("spotify".to_owned()))
                    .unwrap(),
                MobileMusicProviderPreferenceDto {
                    provider: MobileMusicProviderDto::SoundCloud,
                    clear_legacy_key: true,
                }
            );
            // Oversized legacy key fails without signaling cleanup.
            let oversized = "x".repeat(300);
            assert!(
                database
                    .resolve_music_selected_provider(Some(oversized))
                    .is_err()
            );
            database.shutdown().unwrap();
        }
        {
            let reopened = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
            assert_eq!(
                reopened.music_selected_provider().unwrap(),
                MobileMusicProviderDto::SoundCloud
            );
            reopened.shutdown().unwrap();
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn database_owns_monitoring_enabled_and_spotify_opt_out_with_one_time_import() {
        use crate::{
            MobileMusicMonitoringPreferenceDto, MobileMusicSpotifyOptOutPreferenceDto,
            open_ride_database, tests::RIDE_DATABASE_TEST_LOCK,
        };
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::temp_dir().join(format!(
            "cutout-music-monitoring-pref-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        {
            let database = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
            assert!(!database.music_monitoring_enabled().unwrap());
            assert_eq!(
                database.resolve_music_monitoring_enabled(None).unwrap(),
                MobileMusicMonitoringPreferenceDto {
                    enabled: false,
                    clear_legacy_key: false,
                }
            );
            assert_eq!(
                database
                    .resolve_music_monitoring_enabled(Some(true))
                    .unwrap(),
                MobileMusicMonitoringPreferenceDto {
                    enabled: true,
                    clear_legacy_key: true,
                }
            );
            assert_eq!(
                database
                    .resolve_music_monitoring_enabled(Some(false))
                    .unwrap(),
                MobileMusicMonitoringPreferenceDto {
                    enabled: true,
                    clear_legacy_key: true,
                }
            );
            assert!(!database.save_music_monitoring_enabled(false).unwrap());

            assert!(!database.spotify_monitoring_opt_out().unwrap());
            assert_eq!(
                database.resolve_spotify_monitoring_opt_out(None).unwrap(),
                MobileMusicSpotifyOptOutPreferenceDto {
                    opted_out: false,
                    clear_legacy_key: false,
                }
            );
            assert_eq!(
                database
                    .resolve_spotify_monitoring_opt_out(Some(true))
                    .unwrap(),
                MobileMusicSpotifyOptOutPreferenceDto {
                    opted_out: true,
                    clear_legacy_key: true,
                }
            );
            assert_eq!(
                database
                    .resolve_spotify_monitoring_opt_out(Some(false))
                    .unwrap(),
                MobileMusicSpotifyOptOutPreferenceDto {
                    opted_out: true,
                    clear_legacy_key: true,
                }
            );
            assert!(!database.save_spotify_monitoring_opt_out(false).unwrap());
            database.shutdown().unwrap();
        }
        {
            let reopened = open_ride_database(path.to_string_lossy().into_owned()).unwrap();
            assert!(!reopened.music_monitoring_enabled().unwrap());
            assert!(!reopened.spotify_monitoring_opt_out().unwrap());
            reopened.shutdown().unwrap();
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn coordinator_state_owner_tracks_ride_sequence_policy_and_terminal_failures() {
        use super::{MobileMusicCoordinatorStateOwner, MobileMusicPolicyTransition};
        use crate::{MobileMusicHistoryPolicyDto as Policy, MobileMusicHistoryTerminalFailure};

        let lifecycle = MobileMusicProviderLifecycle::new();
        let owner = MobileMusicCoordinatorStateOwner::new();
        let initial = owner.snapshot();
        assert_eq!(initial.correlation_ride_id, None);
        assert_eq!(initial.history_policy, Policy::Disabled);
        assert_eq!(initial.last_recorded_sequence, None);
        assert_eq!(initial.previous_ride_history_failure, None);

        assert!(!owner.reconcile_correlation_ride(None, lifecycle.clone()));
        assert!(owner.reconcile_correlation_ride(Some("ride-1".to_owned()), lifecycle.clone()));
        owner.record_sequence(7);
        assert_eq!(owner.snapshot().last_recorded_sequence, Some(7));
        assert!(!owner.reconcile_correlation_ride(Some("ride-1".to_owned()), lifecycle.clone()));
        assert_eq!(owner.snapshot().last_recorded_sequence, Some(7));

        assert!(owner.reconcile_correlation_ride(Some("ride-2".to_owned()), lifecycle.clone()));
        assert_eq!(
            owner.snapshot().correlation_ride_id.as_deref(),
            Some("ride-2")
        );
        assert_eq!(owner.snapshot().last_recorded_sequence, None);

        owner.record_sequence(12);
        owner.reset_provider_correlation(lifecycle.clone());
        assert_eq!(owner.snapshot().correlation_ride_id, None);
        assert_eq!(owner.snapshot().last_recorded_sequence, None);

        let enable = owner.adopt_history_policy(Policy::OpaqueItem, lifecycle.clone());
        assert_eq!(
            enable,
            MobileMusicPolicyTransition {
                previous_policy: Policy::Disabled,
                current_policy: Policy::OpaqueItem,
                reset_observation_baselines: true,
            }
        );
        let widen = owner.adopt_history_policy(Policy::HumanReadable, lifecycle.clone());
        assert_eq!(
            widen,
            MobileMusicPolicyTransition {
                previous_policy: Policy::OpaqueItem,
                current_policy: Policy::HumanReadable,
                reset_observation_baselines: false,
            }
        );
        let disable = owner.adopt_history_policy(Policy::Disabled, lifecycle);
        assert_eq!(
            disable,
            MobileMusicPolicyTransition {
                previous_policy: Policy::HumanReadable,
                current_policy: Policy::Disabled,
                reset_observation_baselines: true,
            }
        );

        let failure = MobileMusicHistoryTerminalFailure {
            ride_id: "ride-2".to_owned(),
            transitions: Vec::new(),
        };
        owner.record_previous_ride_history_failure(failure.clone());
        assert_eq!(
            owner.snapshot().previous_ride_history_failure,
            Some(failure)
        );
        owner.clear_presentation_history_failures();
        assert_eq!(owner.snapshot().previous_ride_history_failure, None);
    }
}
