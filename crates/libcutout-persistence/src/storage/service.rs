use super::{
    BootstrapSnapshot, COMMAND_QUEUE_CAPACITY, Command, RideDatabase, StorageError,
    canonical_database_path, configure_connection, worker,
};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};
use uuid::Uuid;

struct OwnerEntry {
    path: PathBuf,
    service_id: Uuid,
    bootstrap: BootstrapSnapshot,
    marker_writes: Arc<Mutex<crate::ride_session_marker::MarkerWriteState>>,
    sender: SyncSender<Command>,
    shutting_down: bool,
    worker_alive: Arc<AtomicBool>,
    maintenance_demand: Arc<AtomicU64>,
    diagnostic_recording_enabled: Arc<AtomicBool>,
    diagnostic_recording_available: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

static OWNER: OnceLock<Mutex<Option<OwnerEntry>>> = OnceLock::new();

fn owner() -> &'static Mutex<Option<OwnerEntry>> {
    OWNER.get_or_init(|| Mutex::new(None))
}

pub(super) fn open(path: &Path) -> Result<RideDatabase, StorageError> {
    acquire(path, Uuid::new_v4(), None)
}

pub(super) fn reopen(database: &RideDatabase) -> Result<RideDatabase, StorageError> {
    acquire(&database.path, database.service_id, Some(database))
}

fn acquire(
    path: &Path,
    service_id: Uuid,
    previous: Option<&RideDatabase>,
) -> Result<RideDatabase, StorageError> {
    let canonical_path = canonical_database_path(path)?;
    let mut owner = owner().lock().map_err(|_| StorageError::WorkerStopped)?;
    remove_stale_owner(&mut owner);

    if let Some(existing) = owner.as_ref() {
        if existing.path != canonical_path {
            return Err(StorageError::AlreadyOpenForDifferentPath);
        }
        if existing.shutting_down {
            return Err(StorageError::WorkerStopped);
        }
        return Ok(handle_from(existing));
    }

    let mut connection = Connection::open(&canonical_path)?;
    let bootstrap = configure_connection(&mut connection, &canonical_path)?;
    super::capture_submission::recover(&connection)?;
    let enabled = connection.query_row(
        "SELECT COALESCE((SELECT automatic_enabled FROM diagnostic_recording_preferences WHERE id = 1), 0)",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    let diagnostic_recording_enabled = previous.map_or_else(
        || Arc::new(AtomicBool::new(enabled)),
        |database| Arc::clone(&database.diagnostic_recording_enabled),
    );
    let diagnostic_recording_available = previous.map_or_else(
        || Arc::new(AtomicBool::new(false)),
        |database| Arc::clone(&database.diagnostic_recording_available),
    );
    diagnostic_recording_available.store(false, Ordering::Release);
    diagnostic_recording_enabled.store(enabled, Ordering::Release);
    let (sender, receiver) = mpsc::sync_channel(COMMAND_QUEUE_CAPACITY);
    let worker_alive = previous.map_or_else(
        || Arc::new(AtomicBool::new(true)),
        |database| Arc::clone(&database.worker_alive),
    );
    worker_alive.store(true, Ordering::Release);
    let worker_alive_for_thread = Arc::clone(&worker_alive);
    let maintenance_demand = previous.map_or_else(
        || Arc::new(AtomicU64::new(0)),
        |database| Arc::clone(&database.maintenance_demand),
    );
    let maintenance_demand_for_thread = Arc::clone(&maintenance_demand);
    let diagnostic_recording_for_thread = Arc::clone(&diagnostic_recording_enabled);
    let worker_database_path = canonical_path.clone();
    let join = thread::Builder::new()
        .name("cutout-ride-maps-db".to_owned())
        .spawn(move || {
            worker::run(
                connection,
                worker_database_path,
                &receiver,
                &worker_alive_for_thread,
                &maintenance_demand_for_thread,
                &diagnostic_recording_for_thread,
            );
        })
        .map_err(|error| {
            worker_alive.store(false, Ordering::Release);
            StorageError::WorkerStart(error.to_string())
        })?;
    diagnostic_recording_available.store(true, Ordering::Release);
    let marker_writes = previous.map_or_default(|database| Arc::clone(&database.marker_writes));
    let handle = RideDatabase {
        sender: sender.clone(),
        service_id,
        bootstrap: bootstrap.clone(),
        marker_writes: Arc::clone(&marker_writes),
        path: Arc::new(canonical_path.clone()),
        diagnostic_recording_enabled: Arc::clone(&diagnostic_recording_enabled),
        diagnostic_recording_available: Arc::clone(&diagnostic_recording_available),
        worker_alive: Arc::clone(&worker_alive),
        maintenance_demand: Arc::clone(&maintenance_demand),
    };
    *owner = Some(OwnerEntry {
        path: canonical_path,
        service_id,
        bootstrap,
        marker_writes,
        sender,
        worker_alive,
        maintenance_demand,
        diagnostic_recording_enabled,
        diagnostic_recording_available,
        shutting_down: false,
        join: Some(join),
    });
    Ok(handle)
}

pub(super) fn begin_shutdown(service_id: Uuid) -> Result<SyncSender<Command>, StorageError> {
    let mut owner = owner().lock().map_err(|_| StorageError::WorkerStopped)?;
    let Some(entry) = owner.as_mut() else {
        return Err(StorageError::WorkerStopped);
    };
    if entry.service_id != service_id || entry.shutting_down {
        return Err(StorageError::WorkerStopped);
    }
    entry.shutting_down = true;
    entry
        .diagnostic_recording_available
        .store(false, Ordering::Release);
    Ok(entry.sender.clone())
}

pub(super) fn cancel_shutdown(service_id: Uuid) {
    if let Ok(mut owner) = owner().lock()
        && let Some(entry) = owner.as_mut()
        && entry.service_id == service_id
    {
        entry.shutting_down = false;
        entry
            .diagnostic_recording_available
            .store(true, Ordering::Release);
    }
}

pub(super) fn finish_shutdown(service_id: Uuid) -> Result<(), StorageError> {
    let mut owner = owner().lock().map_err(|_| StorageError::WorkerStopped)?;
    let Some(mut existing) = owner.take() else {
        return Ok(());
    };
    if existing.service_id != service_id {
        *owner = Some(existing);
        return Err(StorageError::WorkerStopped);
    }
    if let Some(join) = existing.join.take() {
        join.join().map_err(|_| StorageError::WorkerStopped)?;
    }
    Ok(())
}

pub(super) fn worker_has_exited(service_id: Uuid) -> bool {
    owner().lock().is_ok_and(|owner| {
        owner.as_ref().is_some_and(|entry| {
            entry.service_id == service_id && !entry.worker_alive.load(Ordering::Acquire)
        })
    })
}

pub(super) fn current_marker_handle(service_id: Uuid) -> Result<RideDatabase, StorageError> {
    let owner = owner().lock().map_err(|_| StorageError::WorkerStopped)?;
    let entry = owner.as_ref().ok_or(StorageError::WorkerStopped)?;
    if entry.service_id != service_id
        || entry.shutting_down
        || !entry.worker_alive.load(Ordering::Acquire)
    {
        return Err(StorageError::WorkerStopped);
    }
    Ok(handle_from(entry))
}

pub(super) fn can_restart(service_id: Uuid) -> bool {
    owner().lock().is_ok_and(|owner| {
        owner
            .as_ref()
            .is_some_and(|entry| entry.service_id == service_id && !entry.shutting_down)
    })
}

#[cfg(test)]
pub(super) fn wait_for_worker_exit(service_id: Uuid) {
    loop {
        let finished = owner().lock().ok().and_then(|owner| {
            let entry = owner.as_ref()?;
            (entry.service_id == service_id)
                .then(|| entry.join.as_ref().map(JoinHandle::is_finished))
                .flatten()
        });
        if finished != Some(false) {
            return;
        }
        thread::yield_now();
    }
}

fn remove_stale_owner(owner: &mut Option<OwnerEntry>) {
    let is_stale = owner.as_ref().is_some_and(|entry| {
        entry.join.as_ref().is_some_and(JoinHandle::is_finished)
            || !entry.worker_alive.load(Ordering::Acquire)
    });
    if is_stale
        && let Some(mut stale) = owner.take()
        && let Some(join) = stale.join.take()
    {
        let _ = join.join();
    }
}

fn handle_from(owner: &OwnerEntry) -> RideDatabase {
    RideDatabase {
        sender: owner.sender.clone(),
        service_id: owner.service_id,
        bootstrap: owner.bootstrap.clone(),
        marker_writes: Arc::clone(&owner.marker_writes),
        path: Arc::new(owner.path.clone()),
        diagnostic_recording_enabled: Arc::clone(&owner.diagnostic_recording_enabled),
        diagnostic_recording_available: Arc::clone(&owner.diagnostic_recording_available),
        worker_alive: Arc::clone(&owner.worker_alive),
        maintenance_demand: Arc::clone(&owner.maintenance_demand),
    }
}

#[cfg(test)]
mod tests {
    use super::{StorageError, begin_shutdown, cancel_shutdown, open, reopen};

    #[test]
    fn acquire_rejects_owner_while_shutting_down() {
        let _guard = crate::tests::test_guard();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("acquire-shutting-down.sqlite");
        let database = open(&path).unwrap();
        let service_id = database.service_id;
        let _ = begin_shutdown(service_id).unwrap();

        let open_result = open(&path);
        let reopen_result = reopen(&database);

        cancel_shutdown(service_id);
        database.shutdown().unwrap();

        assert!(matches!(open_result, Err(StorageError::WorkerStopped)));
        assert!(matches!(reopen_result, Err(StorageError::WorkerStopped)));
    }
}
