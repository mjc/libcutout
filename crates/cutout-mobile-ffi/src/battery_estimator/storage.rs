//! Admission of estimator database work for a single native session.
use crate::MobileConnectionAttemptTokenDto;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const SAVE_INTERVAL_MS: u64 = 60_000;

#[derive(Debug, PartialEq, Eq)]
struct Source {
    token: MobileConnectionAttemptTokenDto,
    pack_revision: Option<u64>,
    config_revision: u64,
}

#[derive(Debug, Default)]
struct State {
    revision: u64,
    source: Option<Source>,
    ready: bool,
    last_save: Option<u64>,
    pending: bool,
}

/// Scopes database restores, preference edits and learned-state saves to one connection.
#[derive(Debug, Default, uniffi::Object)]
pub struct MobileEstimatorStorage(Mutex<State>);

impl MobileEstimatorStorage {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileEstimatorStorage {
    /// Start with no verified device.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Invalidate all outstanding completions, including retries of the same peripheral.
    pub fn reset(&self) {
        let mut state = self.state();
        *state = State {
            revision: state.revision.wrapping_add(1),
            ..State::default()
        };
    }

    /// Re-read only on changed source, or after a failed restore. A user edit supersedes a load.
    pub fn begin(
        &self,
        token: MobileConnectionAttemptTokenDto,
        pack_revision: Option<u64>,
        config_revision: u64,
        editing: bool,
    ) -> Option<u64> {
        if token.platform_identifier.trim().is_empty() {
            return None;
        }
        let source = Source {
            token,
            pack_revision,
            config_revision,
        };
        let mut state = self.state();
        if state.source.as_ref() == Some(&source) {
            if !editing && (state.pending || state.ready) {
                return None;
            }
        } else {
            state.source = Some(source);
            state.ready = false;
            state.last_save = None;
        }
        state.revision = state.revision.wrapping_add(1);
        state.pending = true;
        Some(state.revision)
    }

    /// A failed preference write preserves a previously loaded estimator.
    pub fn finish(&self, revision: u64, success: bool) -> bool {
        let mut state = self.state();
        if !state.pending || state.revision != revision {
            return false;
        }
        state.pending = false;
        state.ready |= success;
        true
    }

    /// Flush a previous estimator before switching attempts or losing verification.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own option values"
    )]
    pub fn needs_reset(&self, verified_token: Option<MobileConnectionAttemptTokenDto>) -> bool {
        self.state()
            .source
            .as_ref()
            .is_some_and(|s| Some(&s.token) != verified_token.as_ref())
    }

    /// Identity that owns the in-memory state, even while a replacement connects.
    #[must_use]
    pub fn identity(&self) -> Option<String> {
        self.state()
            .source
            .as_ref()
            .map(|source| source.token.platform_identifier.trim().to_owned())
    }

    /// Platform timers execute the schedule only while learning is enabled.
    #[must_use]
    pub fn interval_ms(&self, enabled: bool) -> Option<u64> {
        (enabled && self.state().ready).then_some(SAVE_INTERVAL_MS)
    }

    /// Admit a timer tick or a final flush, tolerating wall clock corrections.
    pub fn admit_save(&self, enabled: bool, now_ms: u64, force: bool) -> Option<String> {
        let mut state = self.state();
        if !enabled
            || !state.ready
            || (!force
                && state.last_save.is_some_and(|last| {
                    now_ms
                        .checked_sub(last)
                        .is_some_and(|delta| delta < SAVE_INTERVAL_MS)
                }))
        {
            return None;
        }
        state.last_save = Some(now_ms);
        state
            .source
            .as_ref()
            .map(|source| source.token.platform_identifier.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_follow_successful_restore_and_never_cross_attempts() {
        let owner = MobileEstimatorStorage::new();
        let token = MobileConnectionAttemptTokenDto {
            generation: 1,
            platform_identifier: "board".into(),
        };
        let begin = |edit| owner.begin(token.clone(), Some(2), 7, edit);
        let first = begin(false).unwrap();
        assert!(!owner.needs_reset(Some(token.clone())));
        assert!(owner.needs_reset(None));
        assert_eq!(begin(false), None);
        assert!(owner.finish(first, false));
        let retry = begin(false).unwrap();
        let edit = begin(true).unwrap();
        assert!(!owner.finish(retry, true));
        assert_eq!(owner.admit_save(true, 0, true), None);
        assert!(owner.finish(edit, true));
        assert_eq!(begin(false), None);
        assert_eq!(owner.interval_ms(false), None);
        assert_eq!(owner.interval_ms(true), Some(60_000));
        assert_eq!(owner.admit_save(true, 100, false).as_deref(), Some("board"));
        assert_eq!(owner.admit_save(true, 101, false), None);
        assert!(owner.admit_save(true, 101, true).is_some());
        assert!(owner.finish(begin(true).unwrap(), false));
        assert!(owner.interval_ms(true).is_some());
        let new_pack = owner.begin(token.clone(), Some(3), 7, false).unwrap();
        assert_eq!(owner.interval_ms(true), None);
        let new_config = owner.begin(token.clone(), Some(3), 8, false).unwrap();
        assert!(!owner.finish(new_pack, true));
        owner.reset();
        assert!(!owner.finish(new_config, true));
        assert_eq!(owner.identity(), None);
        assert!(owner.begin(token, Some(3), 8, false).is_some());
    }
}
