//! Shared auto-connect preference persistence and restoration trigger decisions.

use cutout_core::{ConnectionAttemptLifecycle, LinkEvent, LinkStage, RideRestorationPhase};

use crate::{CutoutSessionStateHandle, MobileRideDatabaseError, RideDatabaseHandle};

/// Canonical default for auto-connect when no preference has been persisted yet.
#[uniffi::export]
#[must_use]
pub fn mobile_default_auto_connect_enabled() -> bool {
    true
}

/// Canonical auto-connect preference and migration receipt for platform adapters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileAutoConnectPreferenceDto {
    /// Authoritative stored auto-connect preference (`true` when unset in SQLite).
    pub enabled: bool,
    /// True when a supplied legacy preference was processed and the platform may clear its legacy key.
    pub migrated_legacy: bool,
}

/// Rust-owned decision for what native restoration effect (if any) a preference toggle,
/// startup completion, or nearby-browse action permits.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileAutoConnectRestorationEffectDto {
    /// Keep current link/session state untouched and do not attempt automatic restoration.
    None,
    /// Restoration is permitted; native code may ask `automatic_link_target` for an eligible saved device.
    AttemptRestore,
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Loads the persisted auto-connect preference from SQLite, defaulting to `true` when unset.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if reading SQLite preferences fails.
    pub fn auto_connect_enabled(&self) -> Result<bool, MobileRideDatabaseError> {
        self.inner
            .auto_connect_enabled()
            .map_err(crate::map_ride_database_error)
    }

    /// Persists the auto-connect preference in SQLite and returns the authoritative stored value.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if persisting the preference fails.
    pub fn save_auto_connect_enabled(
        &self,
        enabled: bool,
    ) -> Result<bool, MobileRideDatabaseError> {
        self.inner
            .save_auto_connect_enabled(enabled)
            .map_err(crate::map_ride_database_error)
    }

    /// Resolves the authoritative auto-connect preference in SQLite, performing a one-time
    /// legacy import only when SQLite has no value stored yet.
    /// Existing SQLite values always win over `legacy_enabled`.
    ///
    /// # Errors
    /// Returns a [`MobileRideDatabaseError`] if reading or importing the preference fails.
    pub fn resolve_auto_connect_enabled(
        &self,
        legacy_enabled: Option<bool>,
    ) -> Result<MobileAutoConnectPreferenceDto, MobileRideDatabaseError> {
        if let Some(enabled) = legacy_enabled {
            let stored = self
                .inner
                .import_legacy_auto_connect_enabled(enabled)
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileAutoConnectPreferenceDto {
                enabled: stored,
                migrated_legacy: true,
            })
        } else {
            let stored = self
                .inner
                .auto_connect_enabled()
                .map_err(crate::map_ride_database_error)?;
            Ok(MobileAutoConnectPreferenceDto {
                enabled: stored,
                migrated_legacy: false,
            })
        }
    }
}

fn can_rearm_auto_connect_restoration(connection: &ConnectionAttemptLifecycle) -> bool {
    let view = connection.link_view();
    connection.preferences().permits_restoration
        && *connection.restoration.phase() == RideRestorationPhase::Complete
        && connection.intent != cutout_core::DeviceConnectionIntent::RecordOnly
        && connection.snapshot().token.is_none()
        && view.drain.is_none()
        && connection.scheduled_retry().is_none()
        && view.platform_identifier.is_none()
        && match view.stage {
            LinkStage::Starting | LinkStage::Scanning => true,
            _ => false,
        }
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Updates the Rust-owned auto-connect preference and returns whether native code should
    /// attempt saved-device restoration. Never disconnects or resets an active link.
    ///
    /// Enabling auto-connect only rearms restoration when startup ride restoration is complete,
    /// `permits_restoration` is set, and no active link, selection, drain, or retry exists.
    pub fn apply_auto_connect_preference(
        &self,
        enabled: bool,
    ) -> MobileAutoConnectRestorationEffectDto {
        let mut inner = self.lock_inner();
        inner.link_preferences_mut().auto_connect = enabled;
        if !enabled {
            return MobileAutoConnectRestorationEffectDto::None;
        }
        if !can_rearm_auto_connect_restoration(&inner.session_state().connection) {
            return MobileAutoConnectRestorationEffectDto::None;
        }
        let _ = inner.observe_link(LinkEvent::RestorationFinished, None, None);
        let connection = &inner.session_state().connection;
        if connection.link_view().can_auto_pair()
            && connection.preferences().saved_identifier.is_some()
        {
            MobileAutoConnectRestorationEffectDto::AttemptRestore
        } else {
            MobileAutoConnectRestorationEffectDto::None
        }
    }

    /// Completes startup link restoration on platforms without an asynchronous OS Bluetooth
    /// restoration callback (Android) and returns whether saved-device restoration is eligible.
    /// Never disconnects or resets an active link or preempts an in-flight startup ride restoration.
    pub fn complete_startup_auto_connect_restoration(
        &self,
    ) -> MobileAutoConnectRestorationEffectDto {
        let mut inner = self.lock_inner();
        if !can_rearm_auto_connect_restoration(&inner.session_state().connection) {
            return MobileAutoConnectRestorationEffectDto::None;
        }
        let _ = inner.observe_link(LinkEvent::RestorationFinished, None, None);
        let connection = &inner.session_state().connection;
        if connection.preferences().auto_connect
            && connection.link_view().can_auto_pair()
            && connection.preferences().saved_identifier.is_some()
        {
            MobileAutoConnectRestorationEffectDto::AttemptRestore
        } else {
            MobileAutoConnectRestorationEffectDto::None
        }
    }

    /// Records that the user is browsing nearby devices, suppressing automatic pairing while
    /// keeping any active connection, pending retry, drain, or link stage untouched.
    pub fn begin_nearby_device_browse(&self) -> MobileAutoConnectRestorationEffectDto {
        let mut inner = self.lock_inner();
        let _ = inner.observe_link(LinkEvent::RestorationStarted, None, None);
        MobileAutoConnectRestorationEffectDto::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::RIDE_DATABASE_TEST_LOCK;
    use crate::{MobileConnectionRetryDecisionDto, MobileLinkEventDto, MobileLinkStageDto};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_database_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        std::env::temp_dir().join(format!("cutout-auto-connect-{label}-{nonce}.sqlite"))
    }

    fn open_temp_database(path: &std::path::Path) -> Arc<RideDatabaseHandle> {
        crate::open_ride_database(path.to_string_lossy().into_owned())
            .expect("open isolated test database")
    }

    fn establish_verified_live_link(session: &CutoutSessionStateHandle, identifier: &str) {
        let snapshot = session.begin_connection_attempt(identifier.to_owned(), 1);
        let token = snapshot.token.expect("attempt token");
        session.connection_link_established(token.clone());
        let mut inner = session.lock_inner();
        assert!(inner.finish_detection(&token.into(), true));
    }

    #[test]
    fn default_is_true_and_save_persists_across_reopen() {
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(mobile_default_auto_connect_enabled());

        let path = temp_database_path("persist");
        {
            let database = open_temp_database(&path);
            assert!(database.auto_connect_enabled().expect("read default"));
            assert_eq!(
                database
                    .resolve_auto_connect_enabled(None)
                    .expect("resolve unset"),
                MobileAutoConnectPreferenceDto {
                    enabled: true,
                    migrated_legacy: false,
                }
            );
            assert!(
                !database
                    .save_auto_connect_enabled(false)
                    .expect("persist false")
            );
        }
        {
            let reopened = open_temp_database(&path);
            assert!(!reopened.auto_connect_enabled().expect("reopen false"));
            assert!(
                reopened
                    .save_auto_connect_enabled(true)
                    .expect("persist true")
            );
        }
        {
            let reopened = open_temp_database(&path);
            assert!(reopened.auto_connect_enabled().expect("reopen true"));
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_import_writes_when_unset_and_never_overwrites_existing_false() {
        let _guard = RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = temp_database_path("legacy");
        {
            let database = open_temp_database(&path);
            assert_eq!(
                database
                    .resolve_auto_connect_enabled(Some(false))
                    .expect("import legacy false"),
                MobileAutoConnectPreferenceDto {
                    enabled: false,
                    migrated_legacy: true,
                }
            );
        }
        {
            let reopened = open_temp_database(&path);
            assert!(!reopened.auto_connect_enabled().expect("persisted false"));
            assert_eq!(
                reopened
                    .resolve_auto_connect_enabled(Some(true))
                    .expect("existing false wins over legacy true"),
                MobileAutoConnectPreferenceDto {
                    enabled: false,
                    migrated_legacy: true,
                }
            );
            assert!(
                !reopened
                    .auto_connect_enabled()
                    .expect("still false after ignored legacy true")
            );
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn toggling_auto_connect_off_and_on_follows_rust_link_owner_decisions() {
        let session = CutoutSessionStateHandle::new();
        session.configure_link(true, true);
        session.set_saved_link(Some("board".into()));

        assert_eq!(
            session.apply_auto_connect_preference(false),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(!session.link_view().auto_connect);
        assert_eq!(session.automatic_link_target(vec!["board".into()]), None);

        assert_eq!(
            session.apply_auto_connect_preference(true),
            MobileAutoConnectRestorationEffectDto::AttemptRestore
        );
        assert!(session.link_view().auto_connect);
        assert!(session.link_view().can_auto_pair);
        assert_eq!(
            session
                .automatic_link_target(vec!["board".into()])
                .as_deref(),
            Some("board")
        );

        // Without permits_restoration, enabling auto-connect updates preference without rearming.
        let unpermitted = CutoutSessionStateHandle::new();
        unpermitted.configure_link(false, false);
        unpermitted.set_saved_link(Some("board".into()));
        assert_eq!(
            unpermitted.apply_auto_connect_preference(true),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(unpermitted.link_view().auto_connect);
        assert!(!unpermitted.link_view().can_auto_pair);

        // Without a saved identifier, enabling rearms link restoration for a subsequent load
        // without asking native code to restore right away.
        let unsaved = CutoutSessionStateHandle::new();
        unsaved.configure_link(false, true);
        assert_eq!(
            unsaved.apply_auto_connect_preference(true),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(unsaved.link_view().auto_connect);
        assert!(unsaved.link_view().can_auto_pair);

        // In-flight startup ride restoration must not be preempted by toggling auto-connect on.
        let restoring = CutoutSessionStateHandle::new();
        restoring.configure_link(false, true);
        restoring.set_saved_link(Some("board".into()));
        restoring.start_ride_restoration(true, None);
        assert_eq!(
            restoring.apply_auto_connect_preference(true),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(restoring.link_view().auto_connect);
        assert!(!restoring.link_view().can_auto_pair);

        // Active live connection is never disconnected or reset by toggling auto-connect.
        establish_verified_live_link(&session, "board");
        assert_eq!(
            session.apply_auto_connect_preference(false),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert_eq!(session.link_view().stage, MobileLinkStageDto::Live);
        assert_eq!(
            session.link_view().platform_identifier.as_deref(),
            Some("board")
        );
        assert_eq!(
            session.apply_auto_connect_preference(true),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert_eq!(session.link_view().stage, MobileLinkStageDto::Live);
        assert_eq!(
            session.link_view().platform_identifier.as_deref(),
            Some("board")
        );
    }

    #[test]
    fn startup_restoration_and_browse_nearby_never_disconnect_or_reset_link() {
        let session = CutoutSessionStateHandle::new();
        session.configure_link(true, true);
        session.set_saved_link(Some("board".into()));

        assert_eq!(
            session.complete_startup_auto_connect_restoration(),
            MobileAutoConnectRestorationEffectDto::AttemptRestore
        );
        assert!(session.link_view().can_auto_pair);
        assert_eq!(
            session
                .automatic_link_target(vec!["board".into()])
                .as_deref(),
            Some("board")
        );

        // Browsing nearby while idle suppresses auto-pairing without changing stage.
        assert_eq!(
            session.begin_nearby_device_browse(),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(!session.link_view().can_auto_pair);
        assert_eq!(session.automatic_link_target(vec!["board".into()]), None);
        assert_eq!(session.link_view().stage, MobileLinkStageDto::Starting);

        // Startup completion respects auto_connect = false.
        let disabled = CutoutSessionStateHandle::new();
        disabled.configure_link(false, true);
        disabled.set_saved_link(Some("board".into()));
        assert_eq!(
            disabled.complete_startup_auto_connect_restoration(),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert_eq!(disabled.automatic_link_target(vec!["board".into()]), None);

        // Startup completion does not preempt in-flight startup ride restoration.
        let restoring = CutoutSessionStateHandle::new();
        restoring.configure_link(true, true);
        restoring.set_saved_link(Some("board".into()));
        restoring.start_ride_restoration(true, None);
        assert_eq!(
            restoring.complete_startup_auto_connect_restoration(),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(!restoring.link_view().can_auto_pair);

        // Browsing nearby while Live keeps the verified session intact.
        establish_verified_live_link(&session, "board");
        assert_eq!(
            session.begin_nearby_device_browse(),
            MobileAutoConnectRestorationEffectDto::None
        );
        let live = session.link_view();
        assert_eq!(live.stage, MobileLinkStageDto::Live);
        assert_eq!(live.platform_identifier.as_deref(), Some("board"));
        assert!(session.connection_attempt_snapshot().token.is_some());

        // Browsing nearby while Retrying keeps the scheduled retry intact.
        let token = session
            .connection_attempt_snapshot()
            .token
            .expect("live token");
        let MobileConnectionRetryDecisionDto::Scheduled { retry } =
            session.request_connection_retry(token, 1_000, 500)
        else {
            panic!("expected retry");
        };
        assert_eq!(
            session.begin_nearby_device_browse(),
            MobileAutoConnectRestorationEffectDto::None
        );
        let retrying = session.link_view();
        assert_eq!(retrying.stage, MobileLinkStageDto::Retrying);
        assert_eq!(retrying.retry.as_ref().map(|r| r.token), Some(retry.token));

        // Browsing nearby while draining does not clear the drain state.
        session.apply_link_event(MobileLinkEventDto::Drain { replace: false });
        assert_eq!(
            session.begin_nearby_device_browse(),
            MobileAutoConnectRestorationEffectDto::None
        );
        assert!(session.link_view().draining);
    }
}
