use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use uuid::Uuid;

use crate::{MobileRideMapCore, RideDatabaseHandle, open_ride_database};

pub(crate) static RIDE_DATABASE_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Acquires [`RIDE_DATABASE_TEST_LOCK`], recovering if a prior test panicked.
pub(crate) fn lock_ride_database() -> MutexGuard<'static, ()> {
    RIDE_DATABASE_TEST_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// RAII test harness owning [`RIDE_DATABASE_TEST_LOCK`], a unique temporary
/// directory, and an open [`RideDatabaseHandle`]. Shuts down the database and
/// removes temporary files (including WAL/SHM sidecars) on drop.
#[derive(Debug)]
pub(crate) struct TempRideDb {
    // Field drop runs after `Drop::drop`, so the lock remains held throughout
    // shutdown and directory removal.
    _lock: MutexGuard<'static, ()>,
    dir: PathBuf,
    path: PathBuf,
    db: Option<Arc<RideDatabaseHandle>>,
}

impl TempRideDb {
    pub(crate) fn new(prefix: &str) -> Self {
        let lock = lock_ride_database();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
        fs::create_dir(&dir).expect("create temp ride database directory");
        let path = dir.join("ride.sqlite");
        let db = open_ride_database(path.to_string_lossy().into_owned())
            .expect("open temp ride database");
        Self {
            _lock: lock,
            dir,
            path,
            db: Some(db),
        }
    }

    pub(crate) fn handle(&self) -> Arc<RideDatabaseHandle> {
        Arc::clone(self.db.as_ref().expect("temp ride database is open"))
    }

    pub(crate) fn path_string(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn restored_core(&self) -> Arc<MobileRideMapCore> {
        let core = MobileRideMapCore::with_database(self.handle());
        core.restore(0)
            .expect("database-backed test core restores successfully");
        core
    }

    pub(crate) fn reopen(&mut self) -> Arc<RideDatabaseHandle> {
        self.shutdown();
        let db = open_ride_database(self.path_string()).expect("reopen temp ride database");
        self.db = Some(Arc::clone(&db));
        db
    }

    pub(crate) fn shutdown(&mut self) {
        if let Some(db) = self.db.take() {
            let _ = db.shutdown();
        }
    }
}

impl Drop for TempRideDb {
    fn drop(&mut self) {
        self.shutdown();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
