//! Shared Spotify Web API policy; native SDKs retain credentials and execute HTTP.

use std::sync::{Arc, Mutex, PoisonError};

use cutout_core::MonotonicTimestamp;
use cutout_music::spotify::playback::SpotifyPlaybackError;

use crate::{
    CoreMusicCommand, CoreMusicPlaybackState, MobileMusicCommandDto, MobileMusicPlaybackStateDto,
    MobileMusicProviderWorkState, MobileMusicSnapshotDto,
};
use cutout_application::music::spotify_playback as application;

/// Bounded provider errors; no raw response or credential is included.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MobileSpotifyPlaybackError {
    /// Invalid, oversized or inconsistent playback metadata.
    #[error("invalid Spotify playback response")]
    InvalidPayload,
    /// The native SDK must renew the access token.
    #[error("Spotify authorization expired")]
    Unauthorized,
    /// Provider permissions, account or device refuse playback.
    #[error("Spotify playback access denied")]
    Forbidden,
    /// The provider's current monotonic retry window.
    #[error("Spotify playback rate limited")]
    RateLimited {
        /// Remaining delay before another HTTP effect can be admitted.
        retry_after_milliseconds: u64,
    },
    /// No usable provider response or command.
    #[error("Spotify playback unavailable")]
    Unavailable,
}

impl From<SpotifyPlaybackError> for MobileSpotifyPlaybackError {
    fn from(error: SpotifyPlaybackError) -> Self {
        match error {
            SpotifyPlaybackError::InvalidPayload => Self::InvalidPayload,
            SpotifyPlaybackError::Unauthorized => Self::Unauthorized,
            SpotifyPlaybackError::Forbidden => Self::Forbidden,
            SpotifyPlaybackError::RateLimited {
                retry_after_milliseconds,
            } => Self::RateLimited {
                retry_after_milliseconds,
            },
            SpotifyPlaybackError::Unavailable => Self::Unavailable,
        }
    }
}

/// Immutable, validated Spotify metadata shared by both native consumers.
#[derive(Debug, uniffi::Object)]
pub struct MobileSpotifyPlayback {
    inner: application::SpotifyPlayback,
}

#[uniffi::export]
impl MobileSpotifyPlayback {
    /// Parses native response bytes without accepting audio or unbounded data.
    /// # Errors
    /// Returns a typed invalid-payload error for rejected input.
    #[uniffi::constructor]
    #[allow(clippy::needless_pass_by_value, reason = "UniFFI owns boundary bytes")]
    pub fn parse(body: Vec<u8>) -> Result<Arc<Self>, MobileSpotifyPlaybackError> {
        Ok(Arc::new(Self {
            inner: application::SpotifyPlayback::parse(&body)?,
        }))
    }

    /// Provider playback flag, without issuing a command.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.inner.is_playing()
    }

    /// Device from the current response, never a playback transfer destination.
    #[must_use]
    pub fn device_id(&self) -> Option<String> {
        self.inner.device_id().map(str::to_owned)
    }

    /// Known item identity used by native artwork caching.
    #[must_use]
    pub fn item_identifier(&self) -> Option<String> {
        self.inner.item_identifier().map(str::to_owned)
    }

    /// Validated HTTPS artwork URL without credentials.
    #[must_use]
    pub fn artwork_url(&self) -> Option<String> {
        self.inner.artwork_url().map(str::to_owned)
    }

    /// Retains metadata while removing the active playback device.
    #[must_use]
    pub fn without_active_device(&self) -> Arc<Self> {
        Arc::new(Self {
            inner: self.inner.without_active_device(),
        })
    }

    /// Applies shared lifecycle freshness and capability rules to the observation.
    ///
    /// `can_reconnect` adds Play for stopped, disconnected, stale, and unavailable
    /// playback when the native client can still reach Spotify.
    #[must_use]
    pub fn snapshot(
        &self,
        state: MobileMusicPlaybackStateDto,
        observed_at_ms: u64,
        can_reconnect: bool,
    ) -> MobileMusicSnapshotDto {
        (&self.inner.snapshot(
            CoreMusicPlaybackState::from(state),
            MonotonicTimestamp::new(observed_at_ms),
            can_reconnect,
        ))
            .into()
    }
}

/// Fixed-origin HTTP effect without credentials; the native SDK supplies its token.
#[derive(Clone, Debug, uniffi::Record)]
pub struct MobileSpotifyHttpRequest {
    /// Fully encoded endpoint URL.
    pub url: String,
    /// GET, PUT or POST.
    pub method: String,
}

impl From<application::SpotifyRequest> for MobileSpotifyHttpRequest {
    fn from(request: application::SpotifyRequest) -> Self {
        Self {
            url: request.url,
            method: request.method,
        }
    }
}

/// Rust-owned request and retry policy for one native Web API client.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileSpotifyHttpSession {
    inner: application::SpotifyHttpPolicy,
}

#[uniffi::export]
impl MobileSpotifyHttpSession {
    /// Starts an independent HTTP policy lifetime with no credentials.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: application::SpotifyHttpPolicy::new(),
        })
    }

    /// Admits metadata observation without starting playback.
    /// # Errors
    /// Returns the remaining rate limit or an unavailable effect.
    pub fn playback_request(
        &self,
        now_ms: u64,
    ) -> Result<MobileSpotifyHttpRequest, MobileSpotifyPlaybackError> {
        Ok(self.inner.playback_request(now_ms)?.into())
    }

    /// Admits an explicit command for the observed device only.
    /// # Errors
    /// Refuses invalid device identity, handoff or a current rate limit.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn command_request(
        &self,
        command: MobileMusicCommandDto,
        device_id: String,
        now_ms: u64,
    ) -> Result<MobileSpotifyHttpRequest, MobileSpotifyPlaybackError> {
        Ok(self
            .inner
            .command_request(CoreMusicCommand::from(command), &device_id, now_ms)?
            .into())
    }

    /// Classifies a native response and records rate-limit deadlines.
    /// # Errors
    /// Distinguishes authorization, refusal, rate limit, oversized and unavailable responses.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns boundary strings"
    )]
    pub fn receive_response(
        &self,
        status: u16,
        retry_after: Option<String>,
        body_length: u64,
        now_ms: u64,
    ) -> Result<bool, MobileSpotifyPlaybackError> {
        Ok(self
            .inner
            .receive_response(status, retry_after.as_deref(), body_length, now_ms)?)
    }
}

const MAX_ERROR_CHAIN_DEPTH: usize = 8;

/// Bounded classification of a Spotify authorization or renewal failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSpotifyAuthFailureClassification {
    /// OAuth returned `invalid_grant` or explicitly revoked the refresh token.
    RejectedGrant,
    /// User or system cancelled the authorization attempt.
    Cancelled,
    /// Network, endpoint, expired access token, or other non-revocation failure.
    Recoverable,
}

/// Bounded error entry extracted from a native error chain for classification.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSpotifyErrorChainEntry {
    /// Platform error domain (for example `NSURLErrorDomain`).
    pub domain: String,
    /// Platform error code.
    pub code: i64,
    /// Localized error description.
    pub description: String,
}

/// Outcome of recording a Spotify authorization failure or timeout in Rust.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSpotifyAuthFailureOutcome {
    /// Classified failure reason.
    pub classification: MobileSpotifyAuthFailureClassification,
    /// Whether the native layer must keep the persisted session and token.
    pub preserve_saved_session: bool,
    /// Whether `ensureConnection` may automatically attempt silent renewal.
    pub automatic_renewal_allowed: bool,
    /// Whether explicit user re-authorization is required.
    pub authorization_needs_user_action: bool,
    /// Resulting playback lifecycle state.
    pub playback_state: MobileMusicPlaybackStateDto,
}

/// Kind of failure returned by the Spotify Web API client.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSpotifyWebFailureKind {
    /// HTTP 401; access token may need a single silent renewal.
    Unauthorized,
    /// HTTP 403; account, scope, or device refused playback.
    Forbidden,
    /// Rate limit, network failure, or unavailable endpoint.
    Other,
}

/// Decision produced by Rust when handling a Spotify Web API failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileSpotifyWebFailureDecision {
    /// Attempt a single silent renewal using the retained SDK session.
    Renew,
    /// Keep the saved grant and expose the provider as unavailable.
    Unavailable,
    /// Keep the saved grant and mark playback state as stale.
    Stale,
}

/// Read-only snapshot of Rust-owned Spotify renewal and adapter policy state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileSpotifyRenewalSnapshot {
    /// Whether `ensureConnection` may automatically attempt silent renewal.
    pub automatic_renewal_allowed: bool,
    /// Whether explicit user re-authorization is required.
    pub authorization_needs_user_action: bool,
    /// Whether the current monitoring session already attempted a web-API renewal.
    pub web_renewal_attempted: bool,
    /// Current Spotify playback lifecycle state.
    pub playback_state: MobileMusicPlaybackStateDto,
}

fn classify_error_entry(
    domain: &str,
    code: i64,
    description: &str,
) -> MobileSpotifyAuthFailureClassification {
    let combined = format!("{domain} {description}").to_lowercase();
    // A generic 401 can be a misconfigured refresh endpoint or an expired
    // access token. Neither proves that the saved refresh grant was revoked.
    if combined.contains("invalid_grant")
        || (combined.contains("refresh token") && combined.contains("revoked"))
    {
        return MobileSpotifyAuthFailureClassification::RejectedGrant;
    }
    let is_url_cancelled = domain.eq_ignore_ascii_case("NSURLErrorDomain") && code == -999;
    let is_web_auth_cancelled = domain
        .eq_ignore_ascii_case("com.apple.AuthenticationServices.WebAuthentication")
        && code == 1;
    let is_text_cancelled =
        combined.contains("user cancelled") || combined.contains("user canceled");
    if is_url_cancelled || is_web_auth_cancelled || is_text_cancelled {
        return MobileSpotifyAuthFailureClassification::Cancelled;
    }
    MobileSpotifyAuthFailureClassification::Recoverable
}

fn preserves_saved_session_for(
    is_renewal: bool,
    has_saved_session: bool,
    classification: MobileSpotifyAuthFailureClassification,
) -> bool {
    // Failure of a new permission request says nothing about the old grant.
    if is_renewal {
        match classification {
            MobileSpotifyAuthFailureClassification::RejectedGrant => false,
            MobileSpotifyAuthFailureClassification::Cancelled
            | MobileSpotifyAuthFailureClassification::Recoverable => true,
        }
    } else {
        has_saved_session
    }
}

/// Classifies a single Spotify authorization error entry.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI owns boundary strings"
)]
pub fn spotify_classify_auth_failure(
    domain: String,
    code: i64,
    description: String,
) -> MobileSpotifyAuthFailureClassification {
    classify_error_entry(&domain, code, &description)
}

/// Classifies a bounded native Spotify authorization error chain.
///
/// Inspects at most eight entries. `RejectedGrant` takes precedence over
/// `Cancelled`, which takes precedence over `Recoverable`.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value, reason = "UniFFI owns boundary lists")]
pub fn spotify_classify_auth_failure_chain(
    entries: Vec<MobileSpotifyErrorChainEntry>,
) -> MobileSpotifyAuthFailureClassification {
    let mut saw_cancelled = false;
    for entry in entries.iter().take(MAX_ERROR_CHAIN_DEPTH) {
        match classify_error_entry(&entry.domain, entry.code, &entry.description) {
            MobileSpotifyAuthFailureClassification::RejectedGrant => {
                return MobileSpotifyAuthFailureClassification::RejectedGrant;
            }
            MobileSpotifyAuthFailureClassification::Cancelled => {
                saw_cancelled = true;
            }
            MobileSpotifyAuthFailureClassification::Recoverable => {}
        }
    }
    if saw_cancelled {
        MobileSpotifyAuthFailureClassification::Cancelled
    } else {
        MobileSpotifyAuthFailureClassification::Recoverable
    }
}

/// Returns whether a failed Spotify authorization or renewal must preserve the saved session.
#[uniffi::export]
#[must_use]
pub fn spotify_preserves_saved_session(
    is_renewal: bool,
    has_saved_session: bool,
    classification: MobileSpotifyAuthFailureClassification,
) -> bool {
    preserves_saved_session_for(is_renewal, has_saved_session, classification)
}

#[derive(Debug)]
struct SpotifyRenewalState {
    automatic_renewal_allowed: bool,
    authorization_needs_user_action: bool,
    web_renewal_attempted: bool,
    playback_state: MobileMusicPlaybackStateDto,
}

impl Default for SpotifyRenewalState {
    fn default() -> Self {
        Self {
            automatic_renewal_allowed: true,
            authorization_needs_user_action: false,
            web_renewal_attempted: false,
            playback_state: MobileMusicPlaybackStateDto::Disconnected,
        }
    }
}

impl SpotifyRenewalState {
    fn is_playback_active(&self) -> bool {
        match self.playback_state {
            MobileMusicPlaybackStateDto::Playing | MobileMusicPlaybackStateDto::Paused => true,
            MobileMusicPlaybackStateDto::Stopped
            | MobileMusicPlaybackStateDto::Buffering
            | MobileMusicPlaybackStateDto::Interrupted
            | MobileMusicPlaybackStateDto::Unauthorized
            | MobileMusicPlaybackStateDto::Unavailable
            | MobileMusicPlaybackStateDto::Disconnected
            | MobileMusicPlaybackStateDto::Stale => false,
        }
    }
}

/// Rust-owned renewal retry gate, auth-failure retention, and playback lifecycle policy
/// for one native Spotify adapter instance.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileSpotifyRenewalOwner {
    state: Mutex<SpotifyRenewalState>,
}

impl MobileSpotifyRenewalOwner {
    fn with_state<R>(&self, f: impl FnOnce(&SpotifyRenewalState) -> R) -> R {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        f(&guard)
    }

    fn with_state_mut<R>(&self, f: impl FnOnce(&mut SpotifyRenewalState) -> R) -> R {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut guard)
    }
}

#[uniffi::export]
impl MobileSpotifyRenewalOwner {
    /// Starts a fresh Spotify renewal and lifecycle policy owner.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Returns a snapshot of all owned renewal and lifecycle policy fields.
    #[must_use]
    pub fn snapshot(&self) -> MobileSpotifyRenewalSnapshot {
        self.with_state(|state| MobileSpotifyRenewalSnapshot {
            automatic_renewal_allowed: state.automatic_renewal_allowed,
            authorization_needs_user_action: state.authorization_needs_user_action,
            web_renewal_attempted: state.web_renewal_attempted,
            playback_state: state.playback_state,
        })
    }

    /// Whether `ensureConnection` may trigger an automatic silent renewal.
    #[must_use]
    pub fn automatic_renewal_allowed(&self) -> bool {
        self.with_state(|state| state.automatic_renewal_allowed)
    }

    /// Whether explicit user re-authorization is required.
    #[must_use]
    pub fn authorization_needs_user_action(&self) -> bool {
        self.with_state(|state| state.authorization_needs_user_action)
    }

    /// Whether a web-API 401 renewal was already attempted in this monitoring session.
    #[must_use]
    pub fn web_renewal_attempted(&self) -> bool {
        self.with_state(|state| state.web_renewal_attempted)
    }

    /// Current Spotify playback lifecycle state.
    #[must_use]
    pub fn playback_state(&self) -> MobileMusicPlaybackStateDto {
        self.with_state(|state| state.playback_state)
    }

    /// Whether the current playback state represents active playing or paused playback.
    #[must_use]
    pub fn is_playback_active(&self) -> bool {
        self.with_state(SpotifyRenewalState::is_playback_active)
    }

    /// Resets transient renewal gates when monitoring starts.
    pub fn begin_monitoring(&self) {
        self.with_state_mut(|state| {
            state.authorization_needs_user_action = false;
            state.automatic_renewal_allowed = true;
        });
    }

    /// Clears the per-session web-renewal latch and marks playback disconnected.
    pub fn stop_monitoring(&self) {
        self.with_state_mut(|state| {
            state.web_renewal_attempted = false;
            state.playback_state = MobileMusicPlaybackStateDto::Disconnected;
        });
    }

    /// Re-enables automatic renewal after an initiated or renewed session is accepted.
    pub fn record_session_accepted(&self) {
        self.with_state_mut(|state| {
            state.automatic_renewal_allowed = true;
            state.authorization_needs_user_action = false;
        });
    }

    /// Disables automatic renewal for the remainder of the current monitoring session.
    pub fn record_renewal_failed(&self) {
        self.with_state_mut(|state| {
            state.automatic_renewal_allowed = false;
        });
    }

    /// Records that starting a silent renewal failed before invoking the SDK.
    pub fn record_renewal_start_failed(&self) {
        self.with_state_mut(|state| {
            state.automatic_renewal_allowed = false;
            state.playback_state = MobileMusicPlaybackStateDto::Unavailable;
        });
    }

    /// Records an authorization or renewal failure and decides whether to preserve the session.
    #[must_use]
    pub fn record_authorization_failure(
        &self,
        is_renewal: bool,
        has_saved_session: bool,
        classification: MobileSpotifyAuthFailureClassification,
    ) -> MobileSpotifyAuthFailureOutcome {
        let preserve_saved_session =
            preserves_saved_session_for(is_renewal, has_saved_session, classification);
        self.with_state_mut(|state| {
            state.automatic_renewal_allowed = false;
            if preserve_saved_session {
                state.authorization_needs_user_action = false;
                state.playback_state = MobileMusicPlaybackStateDto::Stale;
            } else {
                state.authorization_needs_user_action = true;
                state.playback_state = MobileMusicPlaybackStateDto::Unauthorized;
            }
            MobileSpotifyAuthFailureOutcome {
                classification,
                preserve_saved_session,
                automatic_renewal_allowed: state.automatic_renewal_allowed,
                authorization_needs_user_action: state.authorization_needs_user_action,
                playback_state: state.playback_state,
            }
        })
    }

    /// Records an authorization or renewal timeout.
    ///
    /// A timed-out renewal preserves the saved session and pauses automatic retry.
    /// A timed-out interactive authorization requires user action and clears credentials.
    #[must_use]
    pub fn record_authorization_timeout(
        &self,
        is_renewal: bool,
    ) -> MobileSpotifyAuthFailureOutcome {
        self.with_state_mut(|state| {
            if is_renewal {
                state.automatic_renewal_allowed = false;
                state.authorization_needs_user_action = false;
                state.playback_state = MobileMusicPlaybackStateDto::Stale;
            } else {
                state.authorization_needs_user_action = true;
                state.playback_state = MobileMusicPlaybackStateDto::Unauthorized;
            }
            MobileSpotifyAuthFailureOutcome {
                classification: MobileSpotifyAuthFailureClassification::Recoverable,
                preserve_saved_session: is_renewal,
                automatic_renewal_allowed: state.automatic_renewal_allowed,
                authorization_needs_user_action: state.authorization_needs_user_action,
                playback_state: state.playback_state,
            }
        })
    }

    /// Updates playback state and clears the web-renewal latch after a successful Web API poll.
    #[must_use]
    pub fn record_web_playback_success(
        &self,
        is_playing: Option<bool>,
    ) -> MobileMusicPlaybackStateDto {
        let next_state = match is_playing {
            Some(true) => MobileMusicPlaybackStateDto::Playing,
            Some(false) => MobileMusicPlaybackStateDto::Paused,
            None => MobileMusicPlaybackStateDto::Stopped,
        };
        self.with_state_mut(|state| {
            state.web_renewal_attempted = false;
            state.playback_state = next_state;
            next_state
        })
    }

    /// Handles a Spotify Web API failure and permits at most one silent renewal per session.
    #[must_use]
    pub fn record_web_failure(
        &self,
        kind: MobileSpotifyWebFailureKind,
        can_attempt_renewal: bool,
    ) -> MobileSpotifyWebFailureDecision {
        self.with_state_mut(|state| match kind {
            MobileSpotifyWebFailureKind::Unauthorized => {
                if !state.web_renewal_attempted && can_attempt_renewal {
                    state.web_renewal_attempted = true;
                    MobileSpotifyWebFailureDecision::Renew
                } else {
                    state.playback_state = MobileMusicPlaybackStateDto::Unavailable;
                    MobileSpotifyWebFailureDecision::Unavailable
                }
            }
            MobileSpotifyWebFailureKind::Forbidden => {
                state.playback_state = MobileMusicPlaybackStateDto::Unavailable;
                MobileSpotifyWebFailureDecision::Unavailable
            }
            MobileSpotifyWebFailureKind::Other => {
                state.playback_state = MobileMusicPlaybackStateDto::Stale;
                MobileSpotifyWebFailureDecision::Stale
            }
        })
    }

    /// Updates playback state from an App Remote player-state observation.
    #[must_use]
    pub fn record_app_remote_player_state(&self, is_paused: bool) -> MobileMusicPlaybackStateDto {
        let next_state = if is_paused {
            MobileMusicPlaybackStateDto::Paused
        } else {
            MobileMusicPlaybackStateDto::Playing
        };
        self.with_state_mut(|state| {
            state.playback_state = next_state;
            next_state
        })
    }

    /// Marks the adapter playback state as disconnected.
    pub fn record_disconnect(&self) {
        self.record_playback_state(MobileMusicPlaybackStateDto::Disconnected);
    }

    /// Marks the adapter playback state as buffering.
    pub fn record_buffering(&self) {
        self.record_playback_state(MobileMusicPlaybackStateDto::Buffering);
    }

    /// Marks the adapter playback state as unavailable.
    pub fn record_unavailable(&self) {
        self.record_playback_state(MobileMusicPlaybackStateDto::Unavailable);
    }

    /// Marks the adapter playback state as unauthorized.
    pub fn record_unauthorized(&self) {
        self.record_playback_state(MobileMusicPlaybackStateDto::Unauthorized);
    }

    /// Transitions playback state to stale when not already stale; returns whether it changed.
    #[must_use]
    pub fn record_stale_if_needed(&self) -> bool {
        self.with_state_mut(|state| {
            if state.playback_state == MobileMusicPlaybackStateDto::Stale {
                false
            } else {
                state.playback_state = MobileMusicPlaybackStateDto::Stale;
                true
            }
        })
    }

    /// Sets the playback lifecycle state explicitly (for example after a handoff completes).
    pub fn record_playback_state(&self, playback_state: MobileMusicPlaybackStateDto) {
        self.with_state_mut(|state| {
            state.playback_state = playback_state;
        });
    }

    /// Records explicit authorization clearing (disconnect or manual re-authorization).
    pub fn clear_authorization(&self) {
        self.with_state_mut(|state| {
            state.authorization_needs_user_action = true;
            state.automatic_renewal_allowed = false;
            state.web_renewal_attempted = false;
            state.playback_state = MobileMusicPlaybackStateDto::Disconnected;
        });
    }

    /// Projects provider work state from Rust-owned flags and current native transport facts.
    #[must_use]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI mirrors the current native transport flags"
    )]
    pub fn monitoring_work_state(
        &self,
        has_listener: bool,
        authorization_pending: bool,
        is_web_api_transport: bool,
        has_access_token: bool,
        app_remote_connected: bool,
    ) -> MobileMusicProviderWorkState {
        if !has_listener {
            return MobileMusicProviderWorkState::Unavailable;
        }
        self.with_state(|state| {
            if state.authorization_needs_user_action {
                return MobileMusicProviderWorkState::RequiresUserAction;
            }
            if authorization_pending {
                return MobileMusicProviderWorkState::AuthorizationPending;
            }
            if is_web_api_transport
                && has_access_token
                && state.playback_state != MobileMusicPlaybackStateDto::Unavailable
            {
                return MobileMusicProviderWorkState::RemotePolling;
            }
            if app_remote_connected {
                return MobileMusicProviderWorkState::Active;
            }
            if state.playback_state == MobileMusicPlaybackStateDto::Unavailable {
                return MobileMusicProviderWorkState::Unavailable;
            }
            if has_access_token {
                return MobileMusicProviderWorkState::CredentialsAvailable;
            }
            MobileMusicProviderWorkState::Unavailable
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_consumers_receive_the_same_validated_snapshot_and_inactive_copy() {
        let playback = MobileSpotifyPlayback::parse(br#"{"device":{"id":"phone"},"is_playing":true,"item":{"type":"track","uri":"spotify:track:abc","name":"Song"}}"#.to_vec()).expect("valid response");
        assert!(playback.is_playing());
        assert_eq!(playback.device_id().as_deref(), Some("phone"));
        let snapshot = playback.snapshot(MobileMusicPlaybackStateDto::Playing, 10, false);
        assert!(snapshot.capabilities.pause);
        assert_eq!(
            snapshot.item.expect("known track").title.as_deref(),
            Some("Song")
        );
        let inactive = playback.without_active_device();
        assert!(inactive.device_id().is_none());
        assert!(
            !inactive
                .snapshot(MobileMusicPlaybackStateDto::Stopped, 20, false)
                .capabilities
                .next
        );
        assert!(
            inactive
                .snapshot(MobileMusicPlaybackStateDto::Stopped, 21, true)
                .capabilities
                .play
        );
        assert!(
            !inactive
                .snapshot(MobileMusicPlaybackStateDto::Playing, 22, true)
                .capabilities
                .play
        );
        assert_eq!(
            inactive.item_identifier().as_deref(),
            Some("spotify:track:abc")
        );
    }

    #[test]
    fn native_http_handle_retains_retry_deadline_across_methods() {
        let session = MobileSpotifyHttpSession::new();
        assert_eq!(session.playback_request(0).expect("read").method, "GET");
        assert!(matches!(
            session.receive_response(429, Some("45".into()), 0, 10),
            Err(MobileSpotifyPlaybackError::RateLimited {
                retry_after_milliseconds: 45_000
            })
        ));
        assert!(matches!(
            session.command_request(MobileMusicCommandDto::Next, "phone".into(), 20),
            Err(MobileSpotifyPlaybackError::RateLimited {
                retry_after_milliseconds: 44_990
            })
        ));
        assert!(
            session
                .command_request(MobileMusicCommandDto::Next, "phone".into(), 45_010)
                .is_ok()
        );
    }

    #[test]
    fn auth_failure_classification_distinguishes_revoked_cancelled_and_recoverable() {
        assert_eq!(
            spotify_classify_auth_failure(
                "NSURLErrorDomain".into(),
                -1202,
                "Server certificate revoked".into(),
            ),
            MobileSpotifyAuthFailureClassification::Recoverable
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                -1,
                "access token expired during a network timeout".into(),
            ),
            MobileSpotifyAuthFailureClassification::Recoverable
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                401,
                "Unauthorized token refresh endpoint".into(),
            ),
            MobileSpotifyAuthFailureClassification::Recoverable
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                401,
                "Invalid token".into(),
            ),
            MobileSpotifyAuthFailureClassification::Recoverable
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                401,
                "invalid_grant".into(),
            ),
            MobileSpotifyAuthFailureClassification::RejectedGrant
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                -1,
                "Refresh token revoked".into(),
            ),
            MobileSpotifyAuthFailureClassification::RejectedGrant
        );
        assert_eq!(
            spotify_classify_auth_failure("NSURLErrorDomain".into(), -999, "cancelled".into()),
            MobileSpotifyAuthFailureClassification::Cancelled
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "com.apple.AuthenticationServices.WebAuthentication".into(),
                1,
                "ASWebAuthenticationSession canceled".into(),
            ),
            MobileSpotifyAuthFailureClassification::Cancelled
        );
        assert_eq!(
            spotify_classify_auth_failure(
                "SPTSessionManagerErrorDomain".into(),
                -1,
                "User cancelled login".into(),
            ),
            MobileSpotifyAuthFailureClassification::Cancelled
        );
    }

    #[test]
    fn auth_failure_chain_respects_precedence_and_depth_bound() {
        let wrapped_rejected = vec![
            MobileSpotifyErrorChainEntry {
                domain: "SPTSessionManagerErrorDomain".into(),
                code: -1,
                description: "Renew session failed".into(),
            },
            MobileSpotifyErrorChainEntry {
                domain: "NSURLErrorDomain".into(),
                code: -999,
                description: "cancelled".into(),
            },
            MobileSpotifyErrorChainEntry {
                domain: "SpotifyOAuthErrorDomain".into(),
                code: 400,
                description: "invalid_grant".into(),
            },
        ];
        assert_eq!(
            spotify_classify_auth_failure_chain(wrapped_rejected),
            MobileSpotifyAuthFailureClassification::RejectedGrant
        );

        let wrapped_cancelled = vec![
            MobileSpotifyErrorChainEntry {
                domain: "SPTSessionManagerErrorDomain".into(),
                code: -1,
                description: "Renew session failed".into(),
            },
            MobileSpotifyErrorChainEntry {
                domain: "NSURLErrorDomain".into(),
                code: -999,
                description: "cancelled".into(),
            },
        ];
        assert_eq!(
            spotify_classify_auth_failure_chain(wrapped_cancelled),
            MobileSpotifyAuthFailureClassification::Cancelled
        );

        let mut deep_chain = (0..MAX_ERROR_CHAIN_DEPTH)
            .map(|idx| MobileSpotifyErrorChainEntry {
                domain: "SPTSessionManagerErrorDomain".into(),
                code: i64::try_from(idx).expect("small index"),
                description: "transient".into(),
            })
            .collect::<Vec<_>>();
        deep_chain.push(MobileSpotifyErrorChainEntry {
            domain: "SpotifyOAuthErrorDomain".into(),
            code: 400,
            description: "invalid_grant".into(),
        });
        assert_eq!(
            spotify_classify_auth_failure_chain(deep_chain),
            MobileSpotifyAuthFailureClassification::Recoverable
        );
    }

    #[test]
    fn saved_session_preservation_matches_renewal_and_permission_upgrade_rules() {
        assert!(spotify_preserves_saved_session(
            false,
            true,
            MobileSpotifyAuthFailureClassification::RejectedGrant
        ));
        assert!(spotify_preserves_saved_session(
            false,
            true,
            MobileSpotifyAuthFailureClassification::Recoverable
        ));
        assert!(spotify_preserves_saved_session(
            false,
            true,
            MobileSpotifyAuthFailureClassification::Cancelled
        ));
        assert!(!spotify_preserves_saved_session(
            false,
            false,
            MobileSpotifyAuthFailureClassification::Recoverable
        ));
        assert!(!spotify_preserves_saved_session(
            true,
            true,
            MobileSpotifyAuthFailureClassification::RejectedGrant
        ));
        assert!(spotify_preserves_saved_session(
            true,
            true,
            MobileSpotifyAuthFailureClassification::Recoverable
        ));
        assert!(spotify_preserves_saved_session(
            true,
            true,
            MobileSpotifyAuthFailureClassification::Cancelled
        ));
    }

    #[test]
    fn renewal_owner_tracks_retry_gate_failures_timeouts_and_clear() {
        let owner = MobileSpotifyRenewalOwner::new();
        assert_eq!(
            owner.snapshot(),
            MobileSpotifyRenewalSnapshot {
                automatic_renewal_allowed: true,
                authorization_needs_user_action: false,
                web_renewal_attempted: false,
                playback_state: MobileMusicPlaybackStateDto::Disconnected,
            }
        );

        // Recoverable renewal failure pauses auto-retry while keeping credentials.
        let recoverable = owner.record_authorization_failure(
            true,
            true,
            MobileSpotifyAuthFailureClassification::Recoverable,
        );
        assert!(recoverable.preserve_saved_session);
        assert!(!recoverable.automatic_renewal_allowed);
        assert!(!recoverable.authorization_needs_user_action);
        assert_eq!(
            recoverable.playback_state,
            MobileMusicPlaybackStateDto::Stale
        );
        assert!(!owner.automatic_renewal_allowed());

        // Restarting monitoring re-enables automatic renewal.
        owner.begin_monitoring();
        assert!(owner.automatic_renewal_allowed());
        assert!(!owner.authorization_needs_user_action());

        // Rejected renewal grant clears session and requires user action.
        let rejected = owner.record_authorization_failure(
            true,
            true,
            MobileSpotifyAuthFailureClassification::RejectedGrant,
        );
        assert!(!rejected.preserve_saved_session);
        assert!(!rejected.automatic_renewal_allowed);
        assert!(rejected.authorization_needs_user_action);
        assert_eq!(
            rejected.playback_state,
            MobileMusicPlaybackStateDto::Unauthorized
        );

        // Accepting a new session clears the user-action gate and re-enables auto-renewal.
        owner.record_session_accepted();
        assert!(owner.automatic_renewal_allowed());
        assert!(!owner.authorization_needs_user_action());

        // Renewal timeout preserves session and pauses auto-renewal.
        let renew_timeout = owner.record_authorization_timeout(true);
        assert!(renew_timeout.preserve_saved_session);
        assert!(!renew_timeout.automatic_renewal_allowed);
        assert!(!renew_timeout.authorization_needs_user_action);
        assert_eq!(
            renew_timeout.playback_state,
            MobileMusicPlaybackStateDto::Stale
        );

        // Interactive authorization timeout clears session and requires user action.
        let auth_timeout = owner.record_authorization_timeout(false);
        assert!(!auth_timeout.preserve_saved_session);
        assert!(auth_timeout.authorization_needs_user_action);
        assert_eq!(
            auth_timeout.playback_state,
            MobileMusicPlaybackStateDto::Unauthorized
        );

        // Clear authorization resets renewal latches and demands user action.
        owner.clear_authorization();
        assert_eq!(
            owner.snapshot(),
            MobileSpotifyRenewalSnapshot {
                automatic_renewal_allowed: false,
                authorization_needs_user_action: true,
                web_renewal_attempted: false,
                playback_state: MobileMusicPlaybackStateDto::Disconnected,
            }
        );

        // Start failure disables auto-renewal and sets unavailable.
        owner.begin_monitoring();
        owner.record_renewal_start_failed();
        assert!(!owner.automatic_renewal_allowed());
        assert_eq!(
            owner.playback_state(),
            MobileMusicPlaybackStateDto::Unavailable
        );

        // Explicit renewal failure helper matches retry gate semantics.
        owner.record_session_accepted();
        assert!(owner.automatic_renewal_allowed());
        owner.record_renewal_failed();
        assert!(!owner.automatic_renewal_allowed());
    }

    #[test]
    fn renewal_owner_gates_web_renewal_and_projects_playback_and_work_state() {
        let owner = MobileSpotifyRenewalOwner::new();
        assert_eq!(
            owner.record_web_failure(MobileSpotifyWebFailureKind::Unauthorized, true),
            MobileSpotifyWebFailureDecision::Renew
        );
        assert!(owner.web_renewal_attempted());
        assert_eq!(
            owner.record_web_failure(MobileSpotifyWebFailureKind::Unauthorized, true),
            MobileSpotifyWebFailureDecision::Unavailable
        );
        assert_eq!(
            owner.playback_state(),
            MobileMusicPlaybackStateDto::Unavailable
        );

        // Accepting a renewed session alone must not clear the 401 loop guard.
        owner.record_session_accepted();
        assert!(owner.web_renewal_attempted());

        // A successful web playback poll clears the latch and updates playback state.
        assert_eq!(
            owner.record_web_playback_success(Some(true)),
            MobileMusicPlaybackStateDto::Playing
        );
        assert!(!owner.web_renewal_attempted());
        assert!(owner.is_playback_active());
        assert_eq!(
            owner.record_web_playback_success(Some(false)),
            MobileMusicPlaybackStateDto::Paused
        );
        assert!(owner.is_playback_active());
        assert_eq!(
            owner.record_web_playback_success(None),
            MobileMusicPlaybackStateDto::Stopped
        );
        assert!(!owner.is_playback_active());

        // Forbidden and other web errors map to unavailable and stale.
        assert_eq!(
            owner.record_web_failure(MobileSpotifyWebFailureKind::Forbidden, true),
            MobileSpotifyWebFailureDecision::Unavailable
        );
        assert_eq!(
            owner.record_web_failure(MobileSpotifyWebFailureKind::Other, true),
            MobileSpotifyWebFailureDecision::Stale
        );
        assert!(!owner.record_stale_if_needed());

        // App Remote observations update active state and disconnect resets cleanly.
        assert_eq!(
            owner.record_app_remote_player_state(false),
            MobileMusicPlaybackStateDto::Playing
        );
        assert!(owner.record_stale_if_needed());
        owner.stop_monitoring();
        assert!(!owner.web_renewal_attempted());
        assert_eq!(
            owner.playback_state(),
            MobileMusicPlaybackStateDto::Disconnected
        );

        // Work state projections mirror provider and auth state precedence.
        assert_eq!(
            owner.monitoring_work_state(false, false, true, true, true),
            MobileMusicProviderWorkState::Unavailable
        );
        assert_eq!(
            owner.monitoring_work_state(true, true, true, true, true),
            MobileMusicProviderWorkState::AuthorizationPending
        );
        assert_eq!(
            owner.monitoring_work_state(true, false, true, true, false),
            MobileMusicProviderWorkState::RemotePolling
        );
        assert_eq!(
            owner.monitoring_work_state(true, false, false, true, true),
            MobileMusicProviderWorkState::Active
        );
        assert_eq!(
            owner.monitoring_work_state(true, false, false, true, false),
            MobileMusicProviderWorkState::CredentialsAvailable
        );
        owner.record_unavailable();
        assert_eq!(
            owner.monitoring_work_state(true, false, true, true, false),
            MobileMusicProviderWorkState::Unavailable
        );
        owner.clear_authorization();
        assert_eq!(
            owner.monitoring_work_state(true, true, true, true, true),
            MobileMusicProviderWorkState::RequiresUserAction
        );
    }
}
