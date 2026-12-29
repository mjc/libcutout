//! The native executor may start workers out of order. Reserve each operation
//! synchronously, then run SQLite work in submission order off the UI thread.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::{
    MobileHorizonScenePreferencesDto, MobileRideDatabaseError, MobileRideDisplayPreferencesDto,
    MobileVehicleKindDto, RideDatabaseHandle, mobile_default_ride_display_preferences,
    mobile_normalize_ride_display_preferences,
};

/// One projection for the instruments, scene, and settings editor.
#[derive(Clone, Debug, uniffi::Record)]
pub struct MobileRideDisplayView {
    pub identity: String,
    pub display: MobileRideDisplayPreferencesDto,
    pub scene: MobileHorizonScenePreferencesDto,
    pub loading: bool,
    pub load_error: Option<String>,
    pub save_error: Option<String>,
}

impl MobileRideDisplayView {
    fn defaults(identity: String, kind: MobileVehicleKindDto) -> Self {
        Self {
            identity,
            display: mobile_default_ride_display_preferences(kind),
            scene: MobileHorizonScenePreferencesDto::default(),
            loading: false,
            load_error: None,
            save_error: None,
        }
    }
}

#[derive(Debug, Clone)]
enum Change {
    Load(MobileVehicleKindDto),
    Save(
        MobileRideDisplayPreferencesDto,
        Option<MobileHorizonScenePreferencesDto>,
    ),
    Scene(MobileHorizonScenePreferencesDto),
}

impl Change {
    fn project(&self, view: &mut MobileRideDisplayView) {
        match self {
            Self::Load(_) => view.loading = true,
            Self::Save(display, scene) => {
                view.display = display.clone();
                if let Some(scene) = scene {
                    view.scene = *scene;
                }
                view.loading = false;
                view.load_error = None;
                view.save_error = None;
            }
            Self::Scene(scene) => {
                view.scene = *scene;
                view.save_error = None;
            }
        }
    }

    fn commit(
        &self,
        id: &str,
        database: Option<&RideDatabaseHandle>,
    ) -> Result<Self, MobileRideDatabaseError> {
        let db = database.ok_or(MobileRideDatabaseError::StorageFailure)?;
        Ok(match self {
            Self::Load(kind) => {
                let view = db.ride_display_settings(id.to_owned(), *kind)?;
                Self::Save(view.display, Some(view.scene))
            }
            Self::Save(display, scene) => Self::Save(
                db.save_ride_display_settings(id.to_owned(), display.clone(), *scene)?,
                *scene,
            ),
            Self::Scene(scene) => {
                Self::Scene(db.save_horizon_scene_preferences(id.to_owned(), *scene)?)
            }
        })
    }
}

#[uniffi::export]
impl RideDatabaseHandle {
    /// Seed a transient editor from one saved device snapshot.
    ///
    /// # Errors
    /// Returns the database failure if either part of the snapshot cannot be read.
    pub fn ride_display_settings(
        &self,
        identity: String,
        kind: MobileVehicleKindDto,
    ) -> Result<MobileRideDisplayView, MobileRideDatabaseError> {
        let target = super::parse_ride_display_target(&identity)?;
        let (display, scene) = self
            .inner
            .ride_display_settings(target, kind.into())
            .map_err(super::map_ride_database_error)?;
        Ok(MobileRideDisplayView {
            display: display.into(),
            scene: scene.into(),
            ..MobileRideDisplayView::defaults(identity, kind)
        })
    }
}

#[derive(Debug)]
struct DisplayState {
    revision: u64,
    kind: MobileVehicleKindDto,
    committed: MobileRideDisplayView,
    persistent: bool,
    queue: VecDeque<(String, Change)>,
}

impl DisplayState {
    fn select(&mut self, identity: String, kind: MobileVehicleKindDto, persistent: bool) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        if self.committed.identity != identity || self.persistent != persistent || !persistent {
            self.committed = MobileRideDisplayView::defaults(identity.clone(), kind);
        }
        self.kind = kind;
        self.committed.load_error = None;
        self.persistent = persistent;
        if persistent {
            self.queue.push_back((identity, Change::Load(kind)));
        }
        self.revision
    }

    fn projection(&self) -> MobileRideDisplayView {
        let mut view = self.committed.clone();
        if self.persistent {
            for (id, edit) in &self.queue {
                if *id == view.identity {
                    edit.project(&mut view);
                }
            }
        }
        view
    }
}

/// Serializes device-scoped reads and writes without holding the view lock during I/O.
#[derive(Debug, uniffi::Object)]
pub struct MobileRideDisplayStore {
    state: Mutex<DisplayState>,
    writer: Mutex<()>,
}

impl MobileRideDisplayStore {
    fn state(&self) -> std::sync::MutexGuard<'_, DisplayState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileRideDisplayStore {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DisplayState {
                revision: 0,
                kind: MobileVehicleKindDto::Unknown,
                committed: MobileRideDisplayView::defaults(
                    String::new(),
                    MobileVehicleKindDto::Unknown,
                ),
                persistent: false,
                queue: VecDeque::new(),
            }),
            writer: Mutex::new(()),
        })
    }

    /// An ephemeral scope isolates a demo from pending real-device completions.
    pub fn select(&self, identity: String, kind: MobileVehicleKindDto, persistent: bool) -> u64 {
        self.state().select(identity, kind, persistent)
    }

    /// Telemetry updates only schedule a read when the selected vehicle or kind changes.
    pub fn follow(
        &self,
        identity: String,
        kind: MobileVehicleKindDto,
        persistent: bool,
    ) -> Option<u64> {
        let mut state = self.state();
        if state.committed.identity == identity
            && state.kind == kind
            && state.persistent == persistent
        {
            return None;
        }
        Some(state.select(identity, kind, persistent))
    }

    /// The renderer can also receive a draft preview before a database read completes.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI exports own option values"
    )]
    pub fn accepts(&self, expected: &str, active: Option<String>) -> bool {
        let state = self.state();
        (state.committed.identity.is_empty() || state.committed.identity == expected)
            && active.as_deref().is_none_or(|id| id == expected)
    }

    /// Check an editor's target before applying optimistic or durable changes.
    pub fn edit(
        &self,
        expected: Option<String>,
        display: Option<MobileRideDisplayPreferencesDto>,
        scene: Option<MobileHorizonScenePreferencesDto>,
        persist: bool,
    ) -> bool {
        let mut state = self.state();
        if let Some(id) = expected
            && (id != state.committed.identity || (display.is_some() && state.projection().loading))
        {
            return false;
        }
        let change = match (display, scene) {
            (Some(display), scene) => {
                Change::Save(mobile_normalize_ride_display_preferences(display), scene)
            }
            (None, Some(scene)) => Change::Scene(scene),
            (None, None) => return false,
        };
        state.enqueue(change, persist);
        true
    }

    /// Finish the batch already submitted at entry. Never cancel a save on navigation.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns database handles"
    )]
    pub fn flush(&self, database: Option<Arc<RideDatabaseHandle>>) {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let count = self.state().queue.len();
        for _ in 0..count {
            let Some((id, change)) = self.state().queue.front().cloned() else {
                break;
            };
            let result = change.commit(&id, database.as_deref());
            let mut state = self.state();
            state.queue.pop_front();
            if !state.persistent || state.committed.identity != id {
                continue;
            }
            match result {
                Ok(saved) => saved.project(&mut state.committed),
                Err(error)
                    if match change {
                        Change::Load(_) => true,
                        _ => false,
                    } =>
                {
                    state.committed.load_error = Some(error.to_string());
                }
                Err(error) => state.committed.save_error = Some(error.to_string()),
            }
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> MobileRideDisplayView {
        self.state().projection()
    }

    /// Invalidate an outstanding presentation callback without cancelling durable work.
    pub fn invalidate(&self) {
        let mut state = self.state();
        state.revision = state.revision.wrapping_add(1);
    }

    #[must_use]
    pub fn is_current(&self, revision: u64) -> bool {
        self.state().revision == revision
    }
}

/// The editor forwards gestures to the same ordered store as the dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MobileRideDisplayEditStatus {
    Loading,
    Ready,
    LoadFailed,
    Saving,
    Saved,
    SaveFailed,
    Dismiss,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileRideDisplayEditDto {
    pub revision: u64,
    pub view: MobileRideDisplayView,
    pub status: MobileRideDisplayEditStatus,
    pub editable: bool,
}

impl DisplayState {
    fn editor(&self, status: MobileRideDisplayEditStatus) -> MobileRideDisplayEditDto {
        use MobileRideDisplayEditStatus as Status;
        MobileRideDisplayEditDto {
            revision: self.revision,
            view: self.projection(),
            status,
            editable: match status {
                Status::Ready | Status::SaveFailed => true,
                _ => false,
            },
        }
    }

    fn read_editor(&self) -> MobileRideDisplayEditDto {
        use MobileRideDisplayEditStatus as Status;
        let view = self.projection();
        self.editor(if view.loading {
            Status::Loading
        } else if view.load_error.is_some() {
            Status::LoadFailed
        } else {
            Status::Ready
        })
    }

    fn enqueue(&mut self, change: Change, persist: bool) {
        self.revision = self.revision.wrapping_add(1);
        if persist && self.persistent {
            self.queue
                .push_back((self.committed.identity.clone(), change));
        } else {
            change.project(&mut self.committed);
        }
    }
}

#[uniffi::export]
impl MobileRideDisplayStore {
    /// Use the existing scope, including any read the dashboard already admitted.
    pub fn open_editor(&self) -> MobileRideDisplayEditDto {
        self.state().read_editor()
    }

    pub fn retry_editor(&self, revision: u64) -> MobileRideDisplayEditDto {
        let mut state = self.state();
        if state.revision != revision {
            return state.editor(MobileRideDisplayEditStatus::Dismiss);
        }
        if state.committed.load_error.is_some() {
            let kind = state.kind;
            let id = state.committed.identity.clone();
            state.select(id, kind, true);
        }
        state.read_editor()
    }

    /// Reject a stale dialog before changing either the optimistic view or SQLite.
    pub fn submit_editor(
        &self,
        revision: u64,
        display: MobileRideDisplayPreferencesDto,
        scene: MobileHorizonScenePreferencesDto,
    ) -> MobileRideDisplayEditDto {
        use MobileRideDisplayEditStatus as Status;
        let mut state = self.state();
        let current = state.projection();
        if state.revision != revision || current.loading || current.load_error.is_some() {
            return state.editor(Status::Dismiss);
        }
        let display = mobile_normalize_ride_display_preferences(display);
        let scene = (current.scene != scene).then_some(scene);
        if display == current.display && scene.is_none() {
            return state.editor(Status::Dismiss);
        }
        state.enqueue(Change::Save(display, scene), true);
        state.editor(if state.persistent {
            Status::Saving
        } else {
            Status::Saved
        })
    }

    /// A completed storage worker may belong to an older selection of this same vehicle.
    pub fn resume_editor(
        &self,
        revision: u64,
        status: MobileRideDisplayEditStatus,
    ) -> MobileRideDisplayEditDto {
        use MobileRideDisplayEditStatus as Status;
        let state = self.state();
        if state.revision != revision {
            return state.editor(Status::Dismiss);
        }
        match status {
            Status::Loading => state.read_editor(),
            Status::Saving if !state.queue.is_empty() => state.editor(Status::Saving),
            Status::Saving if state.committed.save_error.is_some() => {
                state.editor(Status::SaveFailed)
            }
            Status::Saving => state.editor(Status::Saved),
            _ => state.editor(Status::Dismiss),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRidePreviewSpeedDto {
    pub millimeters_per_second: i64,
    pub expires_in_ms: Option<i64>,
}

/// The preview expires when either the aggregate or speed observation becomes stale.
#[uniffi::export]
#[must_use]
pub fn mobile_ride_preview_speed(
    speed: Option<i64>,
    aggregate_at: Option<u64>,
    observed_at: Option<u64>,
    now: u64,
    demo: bool,
) -> Option<MobileRidePreviewSpeedDto> {
    use cutout_application::ride_activity::telemetry_sample_is_fresh;
    if !telemetry_sample_is_fresh(aggregate_at, now) || !telemetry_sample_is_fresh(observed_at, now)
    {
        return None;
    }
    let age = now.checked_sub(aggregate_at?.min(observed_at?))?;
    let remaining = cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS + 1 - age;
    Some(MobileRidePreviewSpeedDto {
        millimeters_per_second: speed?,
        expires_in_ms: (!demo).then(|| i64::try_from(remaining).ok()).flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_edits_survive_reload_and_switch_without_crossing_device_or_demo_boundaries() {
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("display-{}.sqlite", uuid::Uuid::new_v4()));
        let db = crate::open_ride_database(dir.to_string_lossy().into_owned()).unwrap();
        let owner = MobileRideDisplayStore::new();
        let kind = MobileVehicleKindDto::Onewheel;
        let a = "board-a".to_owned();
        let b = "board-b".to_owned();
        let rev = owner.follow(a.clone(), kind, true).unwrap();
        assert_eq!(owner.follow(a.clone(), kind, true), None);
        assert!(!owner.edit(Some(a.clone()), Some(owner.snapshot().display), None, true));
        let mut prefs = owner.snapshot().display;
        prefs.use_metric_units = true;
        let scene = MobileHorizonScenePreferencesDto {
            season: crate::MobileHorizonSeasonDto::Winter,
            sky_time: crate::MobileHorizonSkyTimeDto::Night,
        };
        assert!(owner.edit(None, None, Some(scene), true));
        assert!(owner.edit(None, Some(prefs.clone()), None, true));
        owner.select(a.clone(), kind, true);
        assert_eq!(owner.snapshot().scene, scene);
        assert_eq!(owner.snapshot().display, prefs);
        owner.select(b.clone(), kind, true);
        assert!(!owner.edit(Some(a.clone()), Some(prefs.clone()), None, true));
        assert!(!owner.is_current(rev));
        assert!(!owner.accepts(&a, None));
        assert!(!owner.accepts(&b, Some(a.clone())));
        assert!(owner.accepts(&b, Some(b.clone())));
        owner.flush(Some(Arc::clone(&db)));
        assert_eq!(owner.snapshot().identity, b);
        assert_ne!(owner.snapshot().scene, scene);
        assert_eq!(db.ride_display_preferences(a.clone(), kind).unwrap(), prefs);
        assert_eq!(db.horizon_scene_preferences(a.clone()).unwrap(), scene);
        owner.select(a.clone(), kind, true);
        owner.flush(Some(Arc::clone(&db)));
        let mut changed = prefs.clone();
        changed.use_metric_units = false;
        assert!(owner.edit(Some(a.clone()), Some(changed.clone()), None, true));
        owner.flush(None);
        assert_eq!(owner.snapshot().display, prefs);
        assert!(owner.snapshot().save_error.is_some());
        owner.select("demo".into(), kind, false);
        assert!(owner.edit(None, Some(changed), None, false));
        owner.flush(Some(Arc::clone(&db)));
        assert_eq!(db.ride_display_preferences(a, kind).unwrap(), prefs);
        drop(db);
        let _ = std::fs::remove_file(dir);
    }
    #[test]
    fn editor_follows_the_dashboard_and_rejects_late_saves_even_after_returning() {
        use MobileRideDisplayEditStatus as Status;
        let owner = MobileRideDisplayStore::new();
        let kind = MobileVehicleKindDto::Onewheel;
        owner.select("a".into(), kind, true);
        let pending = owner.open_editor();
        assert_eq!(pending.status, Status::Loading);
        assert!(!pending.editable);
        owner.flush(None);
        let failed = owner.resume_editor(pending.revision, pending.status);
        assert_eq!(failed.status, Status::LoadFailed);
        assert!(!failed.editable);
        let retry = owner.retry_editor(failed.revision);
        assert_eq!(retry.status, Status::Loading);
        owner.select("other".into(), kind, false);
        owner.select("a".into(), kind, false);
        assert_eq!(
            owner.resume_editor(retry.revision, retry.status).status,
            Status::Dismiss
        );
        let demo = owner.open_editor();
        let mut change = demo.view.display.clone();
        change.use_metric_units = !change.use_metric_units;
        assert_eq!(
            owner
                .submit_editor(failed.revision, change.clone(), demo.view.scene)
                .status,
            Status::Dismiss
        );
        assert_eq!(owner.snapshot().display, demo.view.display);
        let applied = owner.submit_editor(demo.revision, change.clone(), demo.view.scene);
        assert_eq!(applied.status, Status::Saved);
        assert_eq!(owner.snapshot().display, change);
        assert_eq!(
            owner
                .submit_editor(applied.revision, change, demo.view.scene)
                .status,
            Status::Dismiss
        );
    }

    #[test]
    fn failed_editor_save_rolls_back_and_retry_commits_both_parts_once() {
        use MobileRideDisplayEditStatus as Status;
        let _guard = crate::tests::RIDE_DATABASE_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("editor-{}.sqlite", uuid::Uuid::new_v4()));
        let db = crate::open_ride_database(dir.to_string_lossy().into_owned()).unwrap();
        let kind = MobileVehicleKindDto::Onewheel;
        let owner = MobileRideDisplayStore::new();
        owner.select("board".into(), kind, true);
        let load = owner.open_editor();
        owner.flush(Some(db.clone()));
        let edit = owner.resume_editor(load.revision, load.status);
        assert!(edit.editable);
        let mut change = edit.view.display.clone();
        change.use_metric_units = !change.use_metric_units;
        let scene = MobileHorizonScenePreferencesDto {
            season: crate::MobileHorizonSeasonDto::Winter,
            sky_time: crate::MobileHorizonSkyTimeDto::Night,
        };
        let saving = owner.submit_editor(edit.revision, change.clone(), scene);
        assert_eq!(saving.status, Status::Saving);
        assert_eq!(owner.snapshot().display, change);
        owner.flush(None);
        let failed = owner.resume_editor(saving.revision, saving.status);
        assert_eq!(failed.status, Status::SaveFailed);
        assert!(failed.editable);
        assert_eq!(owner.snapshot().display, edit.view.display);
        let retry = owner.submit_editor(failed.revision, change.clone(), scene);
        owner.flush(Some(db.clone()));
        let saved = owner.resume_editor(retry.revision, retry.status);
        assert_eq!(saved.status, Status::Saved);
        assert_eq!(saved.view.display, change);
        assert_eq!(db.horizon_scene_preferences("board".into()).unwrap(), scene);
        assert_eq!(
            db.ride_display_preferences("board".into(), kind).unwrap(),
            change
        );
        drop(db);
        let _ = std::fs::remove_file(dir);
    }
}
