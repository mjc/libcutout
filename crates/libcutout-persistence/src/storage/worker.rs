#[cfg(test)]
use super::append_location_with_result;
use super::{
    Command, SegmentStartReasonInput, SpatialSchemaState, abort_pevcap_import, append_location,
    append_location_with_moving_time, append_pevcap_location_batch, append_queued_location_batch,
    append_trail_segment, apply_verified_connection_admission, auto_connect_enabled, backup,
    begin_pevcap_import, checkpoint_location_observation,
    checkpoint_stationary_location_observation, clear_last_connected_device,
    clear_ride_session_marker, clear_selected_device, create_map_point, create_ride,
    create_started_live_ride, create_started_ride, create_trail, default_music_history_policy,
    delete_music_history, device_name, export_ride_json, find_ride, find_ride_filtered,
    finish_pevcap_import, import_legacy_auto_connect_enabled,
    import_legacy_default_music_history_policy, import_legacy_music_monitoring_enabled,
    import_legacy_music_selected_provider, import_legacy_rgb_lighting_accessory_store_bytes,
    import_legacy_share_route_privacy_radius_m, import_legacy_spotify_monitoring_opt_out,
    integrity_check, last_connected_device, list_ride_history_vehicle_options, list_rides,
    load_ride_restore_snapshot, load_summary, load_summary_with_duration, map_points_in_bounds,
    migrate_device_name, music_events, music_history, music_history_policy, music_history_state,
    music_history_with_state, music_monitoring_enabled, music_selected_provider,
    newest_recoverable_ride, pevcap_import_receipt, phone_alarm_preferences,
    project_history_context, project_route_points, rebuild_spatial_indexes,
    reconcile_voltage_sag_model, record_bms_voltage_samples, record_music_event,
    remember_last_connected_device, remember_selected_device, remove_voltage_sag_model,
    rgb_lighting_accessory_store_bytes, ride_session_marker, route_points,
    save_auto_connect_enabled, save_default_music_history_policy, save_device_name,
    save_music_event, save_music_history_policy, save_music_monitoring_enabled,
    save_music_selected_provider, save_phone_alarm_preferences,
    save_rgb_lighting_accessory_store_bytes, save_ride_session_marker, save_selected_device,
    save_share_route_privacy_radius_m, save_spotify_monitoring_opt_out, save_voltage_sag_model,
    selected_device, settle_inactive_live_ride, settle_recovered_ride,
    share_route_privacy_radius_m, spotify_monitoring_opt_out, sqlite_capabilities,
    trail_segments_in_bounds, transition_ride_with_telemetry,
    update_ride_map_metadata_with_moving_time, voltage_sag_model,
};
use rusqlite::Connection;
use std::ops::ControlFlow;
use std::path::PathBuf;
#[cfg(test)]
use std::sync::mpsc::SyncSender;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::Receiver,
};
use std::time::{Duration, Instant};

#[cfg(test)]
static DROP_NEXT_PEVCAP_FINISH_RESPONSE: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(super) fn drop_next_pevcap_finish_response_for_test() {
    DROP_NEXT_PEVCAP_FINISH_RESPONSE.store(true, Ordering::Release);
}

pub(super) fn run(
    connection: Connection,
    database_path: PathBuf,
    receiver: &Receiver<Command>,
    worker_alive: &AtomicBool,
    maintenance_demand: &Arc<AtomicU64>,
    diagnostic_recording_enabled: &AtomicBool,
) {
    let mut worker = DatabaseWorker {
        connection,
        database_path,
        legacy_artifact_scan: None,
        capture_cleanup_cursor: None,
        spatial_schema: SpatialSchemaState::Uninitialized,
        worker_alive,
        maintenance_demand,
        diagnostic_recording_enabled,
    };
    if super::live_capture::interrupt_active(&worker.connection).is_err() {
        worker.worker_alive.store(false, Ordering::Release);
        return;
    }
    let mut normalization_state = worker.normalize_maintenance_batch();
    let mut last_command_at = Instant::now();
    let mut next_compaction_attempt = last_command_at + Duration::from_secs(5);
    let mut deferred = None;
    loop {
        if let Some(command) = deferred.take() {
            last_command_at = Instant::now();
            note_capture_cleanup(
                &mut worker,
                &command,
                &mut normalization_state,
                &mut next_compaction_attempt,
                last_command_at,
            );
            if dispatch_command(&mut worker, command, receiver, &mut deferred).is_break() {
                break;
            }
            continue;
        }
        let idle_delay = maintenance_idle_delay(normalization_state);
        match receiver.recv_timeout(idle_delay) {
            Ok(command) => {
                last_command_at = Instant::now();
                note_capture_cleanup(
                    &mut worker,
                    &command,
                    &mut normalization_state,
                    &mut next_compaction_attempt,
                    last_command_at,
                );
                if dispatch_command(&mut worker, command, receiver, &mut deferred).is_break() {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let observed_demand = worker.maintenance_demand.load(Ordering::Acquire);
                match receiver.try_recv() {
                    Ok(command) => {
                        last_command_at = Instant::now();
                        note_capture_cleanup(
                            &mut worker,
                            &command,
                            &mut normalization_state,
                            &mut next_compaction_attempt,
                            last_command_at,
                        );
                        if dispatch_command(&mut worker, command, receiver, &mut deferred)
                            .is_break()
                        {
                            break;
                        }
                        continue;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
                if normalization_state != super::normalization::BatchState::Finished {
                    normalization_state = worker.normalize_maintenance_batch();
                } else if last_command_at.elapsed() >= Duration::from_secs(5)
                    && Instant::now() >= next_compaction_attempt
                {
                    let compacted = super::normalization::compact_if_safe(
                        &mut worker.connection,
                        &worker.database_path,
                        worker.maintenance_demand,
                        observed_demand,
                    );
                    next_compaction_attempt = Instant::now()
                        + match compacted {
                            Ok(super::normalization::CompactionState::Complete) => {
                                Duration::from_hours(24)
                            }
                            Ok(super::normalization::CompactionState::Deferred) | Err(_) => {
                                Duration::from_secs(60)
                            }
                        };
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    worker.stop();
}

fn note_capture_cleanup(
    worker: &mut DatabaseWorker<'_>,
    command: &Command,
    normalization_state: &mut super::normalization::BatchState,
    next_compaction_attempt: &mut Instant,
    last_command_at: Instant,
) {
    if requests_capture_cleanup(command) {
        worker.capture_cleanup_cursor = None;
        *normalization_state = super::normalization::BatchState::Pending;
        *next_compaction_attempt = last_command_at + Duration::from_secs(5);
    }
}

/// Location writes already sitting in the queue share one synced commit.
///
/// The callback admits a bounded group and then waits, so those commands are queued together.
/// A command that is not another location write stays in `deferred` and runs after the commit.
fn dispatch_command(
    worker: &mut DatabaseWorker<'_>,
    command: Command,
    receiver: &Receiver<Command>,
    deferred: &mut Option<Command>,
) -> ControlFlow<()> {
    match command {
        Command::AppendLocationAsync { .. } => {
            let mut batch = vec![command];
            // A callback queues a group without waiting on each write. Keep taking location
            // writes until the group stops, the batch is full, or another command arrives.
            // The wait ends as soon as the next command is sent; a lone write commits after it.
            loop {
                take_queued_location_writes(receiver, &mut batch, deferred);
                if batch.len() >= 32 || deferred.is_some() {
                    break;
                }
                match receiver.recv_timeout(Duration::from_millis(15)) {
                    Ok(command @ Command::AppendLocationAsync { .. }) => batch.push(command),
                    Ok(command) => {
                        *deferred = Some(command);
                        break;
                    }
                    Err(
                        std::sync::mpsc::RecvTimeoutError::Timeout
                        | std::sync::mpsc::RecvTimeoutError::Disconnected,
                    ) => break,
                }
            }
            if batch.len() == 1
                && let Some(command) = batch.pop()
            {
                return worker.dispatch(command);
            }
            append_queued_location_batch(&mut worker.connection, batch);
            ControlFlow::Continue(())
        }
        Command::RecordRideMeasurementAsync { sample } => {
            let mut samples = vec![sample];
            while samples.len() < 64 {
                match receiver.try_recv() {
                    Ok(Command::RecordRideMeasurementAsync { sample }) => samples.push(sample),
                    Ok(other) => {
                        *deferred = Some(other);
                        break;
                    }
                    Err(
                        std::sync::mpsc::TryRecvError::Empty
                        | std::sync::mpsc::TryRecvError::Disconnected,
                    ) => break,
                }
            }
            match worker
                .connection
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            {
                Ok(transaction) => {
                    for sample in &samples {
                        if let Err(error) = super::ride_measurements::record_sample_in_transaction(
                            &transaction,
                            sample,
                        ) {
                            eprintln!(
                                "libcutout-persistence: failed to record ride measurement sample for ride {}: {error}",
                                sample.ride_id.uuid()
                            );
                        }
                    }
                    if let Err(error) = transaction.commit() {
                        eprintln!(
                            "libcutout-persistence: failed to commit {} ride measurement sample(s): {error}",
                            samples.len()
                        );
                    }
                }
                Err(error) => {
                    eprintln!(
                        "libcutout-persistence: failed to begin ride measurement transaction for {} sample(s): {error}",
                        samples.len()
                    );
                }
            }
            ControlFlow::Continue(())
        }
        other => worker.dispatch(other),
    }
}

fn take_queued_location_writes(
    receiver: &Receiver<Command>,
    batch: &mut Vec<Command>,
    deferred: &mut Option<Command>,
) {
    while batch.len() < 32 {
        match receiver.try_recv() {
            Ok(command @ Command::AppendLocationAsync { .. }) => batch.push(command),
            Ok(command) => {
                *deferred = Some(command);
                break;
            }
            Err(
                std::sync::mpsc::TryRecvError::Empty | std::sync::mpsc::TryRecvError::Disconnected,
            ) => break,
        }
    }
}

fn requests_capture_cleanup(command: &Command) -> bool {
    use super::capture_submission::Command as SubmissionCommand;
    match command {
        Command::CaptureSubmission(
            SubmissionCommand::Apply { .. } | SubmissionCommand::Evidence { save: Some(_), .. },
        )
        | Command::FinishPevcapImport { .. }
        | Command::AbortPevcapImport { .. }
        | Command::FinishLiveCapture { .. }
        | Command::FinalizeLiveCapture { .. } => true,
        _ => false,
    }
}

fn maintenance_idle_delay(state: super::normalization::BatchState) -> Duration {
    match state {
        super::normalization::BatchState::Pending => Duration::ZERO,
        super::normalization::BatchState::Deferred | super::normalization::BatchState::Finished => {
            Duration::from_secs(1)
        }
    }
}

struct DatabaseWorker<'a> {
    connection: Connection,
    database_path: PathBuf,
    legacy_artifact_scan: Option<super::normalization::LegacyArtifactScan>,
    capture_cleanup_cursor: Option<String>,
    spatial_schema: SpatialSchemaState,
    worker_alive: &'a AtomicBool,
    maintenance_demand: &'a Arc<AtomicU64>,
    diagnostic_recording_enabled: &'a AtomicBool,
}

impl DatabaseWorker<'_> {
    fn normalize_maintenance_batch(&mut self) -> super::normalization::BatchState {
        let Ok(mut busy_timeout) =
            super::normalization::MaintenanceBusyTimeout::enter(&mut self.connection)
        else {
            return super::normalization::BatchState::Deferred;
        };
        let state = Self::normalize_maintenance_batch_with_timeout(
            busy_timeout.connection_mut(),
            &self.database_path,
            &mut self.legacy_artifact_scan,
            &mut self.capture_cleanup_cursor,
        );
        if busy_timeout.restore().is_err() {
            super::normalization::BatchState::Deferred
        } else {
            state
        }
    }

    fn normalize_maintenance_batch_with_timeout(
        connection: &mut Connection,
        database_path: &std::path::Path,
        legacy_artifact_scan: &mut Option<super::normalization::LegacyArtifactScan>,
        capture_cleanup_cursor: &mut Option<String>,
    ) -> super::normalization::BatchState {
        use super::normalization::BatchState;
        // Retire receipted captures on every pass. Older normalization work does not
        // hold an already-sent session in the library.
        let capture_cleanup = super::capture_submission::cleanup_sent_capture_batch(
            connection,
            capture_cleanup_cursor,
        )
        .unwrap_or(BatchState::Deferred);
        let rest = Self::normalize_retained_storage(
            connection,
            database_path,
            legacy_artifact_scan,
            capture_cleanup_cursor,
        );
        if capture_cleanup == BatchState::Pending || rest == BatchState::Pending {
            BatchState::Pending
        } else if capture_cleanup == BatchState::Deferred || rest == BatchState::Deferred {
            BatchState::Deferred
        } else {
            BatchState::Finished
        }
    }

    fn normalize_retained_storage(
        connection: &mut Connection,
        database_path: &std::path::Path,
        legacy_artifact_scan: &mut Option<super::normalization::LegacyArtifactScan>,
        capture_cleanup_cursor: &mut Option<String>,
    ) -> super::normalization::BatchState {
        match super::bms_voltage::normalize_legacy_batch(
            connection,
            legacy_artifact_scan
                .as_ref()
                .and_then(super::normalization::LegacyArtifactScan::backfill_digest),
        ) {
            Ok(super::normalization::BatchState::Finished) => {}
            Ok(state) => return state,
            Err(_) => return super::normalization::BatchState::Deferred,
        }
        match super::normalization::remove_redundant_semantic_batch(
            connection,
            legacy_artifact_scan
                .as_ref()
                .and_then(super::normalization::LegacyArtifactScan::backfill_digest),
        ) {
            Ok(super::normalization::BatchState::Pending) => {
                super::normalization::BatchState::Pending
            }
            Ok(super::normalization::BatchState::Deferred) | Err(_) => {
                super::normalization::BatchState::Deferred
            }
            Ok(super::normalization::BatchState::Finished) => {
                match super::normalization::normalize_legacy_artifact_batch(
                    connection,
                    database_path,
                    legacy_artifact_scan,
                ) {
                    Ok(super::normalization::ArchiveState::Pending) => {
                        super::normalization::BatchState::Pending
                    }
                    Ok(super::normalization::ArchiveState::Deferred) | Err(_) => {
                        super::normalization::BatchState::Deferred
                    }
                    Ok(super::normalization::ArchiveState::Finished) => {
                        super::capture_submission::cleanup_sent_capture_batch(
                            connection,
                            capture_cleanup_cursor,
                        )
                        .unwrap_or(super::normalization::BatchState::Deferred)
                    }
                }
            }
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the exhaustive command protocol remains visible in one dispatch table"
    )]
    fn dispatch(&mut self, command: Command) -> ControlFlow<()> {
        let connection = &mut self.connection;
        let spatial_schema = &mut self.spatial_schema;
        let worker_alive = self.worker_alive;
        match command {
            Command::PhoneControl(command) => {
                super::phone_control::dispatch(connection, command);
            }
            Command::RideAnalytics(command) => {
                super::ride_analytics::dispatch(connection, command);
            }
            Command::BatteryEstimator(command) => {
                super::battery_estimator::dispatch(connection, command);
            }
            Command::RideDisplay(command) => {
                super::ride_display::dispatch(connection, command);
            }
            Command::Garage(command) => {
                super::garage::dispatch(connection, command);
            }
            Command::DeviceDrivetrain(command) => {
                super::device_drivetrain::dispatch(connection, command);
            }
            Command::DeviceVehicle(command) => {
                super::device_vehicle::dispatch(connection, command);
            }
            Command::CaptureSubmission(command) => {
                super::capture_submission::dispatch(connection, command);
            }
            Command::BeginLiveCapture {
                id,
                header_json,
                started_at_ms,
                reply,
            } => {
                let _ = reply.send(super::live_capture::begin(
                    connection,
                    id,
                    &header_json,
                    started_at_ms,
                ));
            }
            Command::AppendLiveCaptureEvent {
                id,
                kind,
                receipt_monotonic_ms,
                source_monotonic_offset_ms,
                source_wall_clock_unix_ms,
                payload,
                location,
                ble_record,
                reply,
            } => {
                let _ = reply.send(super::live_capture::append(
                    connection,
                    &super::live_capture::LiveCaptureEventAppend {
                        id,
                        kind,
                        receipt_monotonic_ms,
                        source_monotonic_offset_ms,
                        source_wall_clock_unix_ms,
                        payload: &payload,
                        location: location.as_ref(),
                        ble_record: ble_record.as_deref(),
                    },
                ));
            }
            Command::AppendLiveCaptureEvents { events, reply } => {
                let _ = reply.send(super::live_capture::append_events(connection, &events));
            }
            Command::FinishLiveCapture {
                id,
                finished_at_ms,
                integrity,
                reply,
            } => {
                let _ = reply.send(super::live_capture::finish(
                    connection,
                    id,
                    finished_at_ms,
                    integrity,
                ));
            }
            Command::FinalizeLiveCapture {
                id,
                header_json,
                finished_at_ms,
                integrity,
                reply,
            } => {
                let _ = reply.send(super::live_capture::finalize(
                    connection,
                    id,
                    &header_json,
                    finished_at_ms,
                    integrity,
                ));
            }
            Command::UpdateLiveCaptureHeader {
                id,
                header_json,
                reply,
            } => {
                let _ = reply.send(super::live_capture::update_header(
                    connection,
                    id,
                    &header_json,
                ));
            }
            Command::ReadLiveCapture {
                id,
                after_sequence,
                limit,
                reply,
            } => {
                let _ = reply.send(super::live_capture::read(
                    connection,
                    id,
                    after_sequence,
                    limit,
                ));
            }
            Command::WriteLiveSubmissionExport { id, path, reply } => {
                let _ = reply.send(super::live_capture::write_submission_export(
                    connection, id, &path,
                ));
            }
            Command::ReadLiveCaptureSemanticTelemetry {
                id,
                sequence,
                reply,
            } => {
                let _ = reply.send(super::live_capture::read_semantic_telemetry(
                    connection, id, sequence,
                ));
            }
            Command::RetainLiveCaptureContext {
                id,
                header_json,
                context_json,
                reply,
            } => {
                let _ = reply.send(super::live_capture_history::retain_context(
                    connection,
                    id,
                    &header_json,
                    &context_json,
                ));
            }
            Command::ListLiveCaptureHistory {
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(super::live_capture_history::list(
                    connection,
                    cursor.as_ref(),
                    limit,
                ));
            }
            Command::RecordedCaptureLookup { id, reply } => {
                let _ = reply.send(super::recorded_capture::receipt_for_id(connection, id));
            }
            Command::ListPevcapCaptures {
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(super::capture_history::list(connection, cursor, limit));
            }
            Command::BeginCaptureData {
                digest,
                encoding,
                artifact_size,
                reply,
            } => {
                let _ = reply.send(super::capture_data::begin(
                    connection,
                    &digest,
                    encoding,
                    artifact_size,
                ));
            }
            Command::AppendCaptureData {
                digest,
                sequence,
                chunk,
                reply,
            } => {
                let _ = reply.send(super::capture_data::append(
                    connection, &digest, sequence, &chunk,
                ));
            }
            Command::PublishCaptureData {
                digest,
                source_artifact_id,
                reply,
            } => {
                let result = match source_artifact_id {
                    Some(source_artifact_id) => super::capture_data::publish_with_submission_alias(
                        connection,
                        &digest,
                        source_artifact_id,
                    ),
                    None => super::capture_data::publish(connection, &digest),
                };
                let _ = reply.send(result);
            }
            Command::AbortCaptureData { digest, reply } => {
                let _ = reply.send(super::capture_data::abort(connection, &digest));
            }
            Command::CaptureDataChunk {
                digest,
                sequence,
                reply,
            } => {
                let _ = reply.send(super::capture_data::chunk(connection, &digest, sequence));
            }
            Command::Capabilities { reply } => {
                let _ = reply.send(sqlite_capabilities(connection));
            }
            Command::IntegrityCheck { reply } => {
                let _ = reply.send(integrity_check(connection));
            }
            Command::CreateRide {
                source,
                created_at_ms,
                monotonic_created_at_ms,
                reply,
            } => {
                let _ = reply.send(create_ride(
                    connection,
                    source,
                    created_at_ms,
                    monotonic_created_at_ms,
                ));
            }
            Command::AddRidePhoto {
                ride_id,
                jpeg,
                reply,
            } => {
                let _ = reply.send(super::ride_photos::add(connection, ride_id, &jpeg));
            }
            Command::RidePhotos { ride_id, reply } => {
                let _ = reply.send(super::ride_photos::list(connection, ride_id));
            }
            Command::RemoveRidePhoto {
                ride_id,
                photo_id,
                reply,
            } => {
                let _ = reply.send(super::ride_photos::remove(connection, ride_id, photo_id));
            }
            Command::CreateStartedLiveRide {
                created_at_ms,
                monotonic_created_at_ms,
                candidate_vehicle,
                music_history_policy,
                reply,
            } => {
                let result = create_started_live_ride(
                    connection,
                    created_at_ms,
                    monotonic_created_at_ms,
                    candidate_vehicle.as_deref(),
                    music_history_policy,
                );
                let _ = reply.send(result);
            }
            Command::SettleRecoveredRide {
                ride_id,
                discard_empty,
                occurred_at_ms,
                monotonic_at_ms,
                replacement_candidate_vehicle,
                reply,
            } => {
                let _ = reply.send(settle_recovered_ride(
                    connection,
                    ride_id,
                    discard_empty,
                    occurred_at_ms,
                    monotonic_at_ms,
                    replacement_candidate_vehicle.as_deref(),
                ));
            }
            Command::SettleInactiveLiveRide {
                ride_id,
                expected_evidence,
                occurred_at_ms,
                monotonic_at_ms,
                replacement_candidate_vehicle,
                reply,
            } => {
                let _ = reply.send(settle_inactive_live_ride(
                    connection,
                    ride_id,
                    expected_evidence,
                    occurred_at_ms,
                    monotonic_at_ms,
                    replacement_candidate_vehicle.as_deref(),
                ));
            }
            Command::CreateStartedRide {
                source,
                created_at_ms,
                monotonic_created_at_ms,
                candidate_vehicle,
                occurred_at_ms,
                reply,
            } => {
                let _ = reply.send(create_started_ride(
                    connection,
                    source,
                    created_at_ms,
                    monotonic_created_at_ms,
                    candidate_vehicle.as_deref(),
                    occurred_at_ms,
                ));
            }
            Command::UpdateRideMapMetadata {
                ride_id,
                candidate_vehicle,
                associated_vehicle,
                associated_at_ms,
                last_telemetry_at_ms,
                motion,
                moving_time_observation,
                inactivity_evidence,
                reply,
            } => {
                let _ = reply.send(update_ride_map_metadata_with_moving_time(
                    connection,
                    ride_id,
                    candidate_vehicle.as_deref(),
                    associated_vehicle.as_deref(),
                    associated_at_ms,
                    last_telemetry_at_ms,
                    motion,
                    moving_time_observation,
                    inactivity_evidence,
                ));
            }
            Command::RecordBmsVoltageSamples { samples, reply } => {
                let _ = reply.send(record_bms_voltage_samples(connection, &samples));
            }
            Command::SaveSelectedDevice {
                platform_identifier,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(save_selected_device(
                    connection,
                    &platform_identifier,
                    updated_at_ms,
                ));
            }
            Command::RememberSelectedDevice {
                platform_identifier,
                display_name,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(remember_selected_device(
                    connection,
                    &platform_identifier,
                    display_name.as_deref(),
                    updated_at_ms,
                ));
            }
            Command::SaveDeviceName {
                platform_identifier,
                display_name,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(save_device_name(
                    connection,
                    &platform_identifier,
                    &display_name,
                    updated_at_ms,
                ));
            }
            Command::MigrateDeviceName {
                platform_identifier,
                display_name,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(migrate_device_name(
                    connection,
                    &platform_identifier,
                    &display_name,
                    updated_at_ms,
                ));
            }
            Command::DeviceName {
                platform_identifier,
                reply,
            } => {
                let _ = reply.send(device_name(connection, &platform_identifier));
            }
            Command::ResolveRememberedDevice {
                requested,
                legacy,
                name,
                now,
                reply,
            } => {
                let _ = reply.send(super::resolve_remembered_device(
                    connection,
                    requested.as_deref(),
                    legacy.as_deref(),
                    name.as_deref(),
                    now,
                ));
            }
            Command::SelectedDevice { reply } => {
                let _ = reply.send(selected_device(connection));
            }
            Command::ClearSelectedDevice { reply } => {
                let _ = reply.send(clear_selected_device(connection));
            }
            Command::RememberLastConnectedDevice {
                platform_identifier,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(remember_last_connected_device(
                    connection,
                    &platform_identifier,
                    updated_at_ms,
                ));
            }
            Command::VerifiedConnectionAdmission {
                platform_identifier,
                updated_at_ms,
                lifecycle_mutations,
                metadata,
                unselected_metadata,
                reply,
            } => {
                let result = apply_verified_connection_admission(
                    connection,
                    &platform_identifier,
                    updated_at_ms,
                    &lifecycle_mutations,
                    metadata.as_ref(),
                    unselected_metadata.as_ref(),
                );
                let _ = reply.send(result);
            }
            Command::LastConnectedDevice { reply } => {
                let _ = reply.send(last_connected_device(connection));
            }
            Command::ClearLastConnectedDevice { reply } => {
                let _ = reply.send(clear_last_connected_device(connection));
            }
            Command::RideAutostartEnabled { reply } => {
                let result = connection.query_row(
                    "SELECT COALESCE((SELECT autostart_enabled FROM ride_recording_preferences WHERE id = 1), 1)",
                    [],
                    |row| row.get::<_, bool>(0),
                ).map_err(Into::into);
                let _ = reply.send(result);
            }
            Command::SaveAutomaticDiagnosticRecordingEnabled { enabled, reply } => {
                let result = connection.execute(
                    "INSERT INTO diagnostic_recording_preferences (id, automatic_enabled) VALUES (1, ?1)
                     ON CONFLICT(id) DO UPDATE SET automatic_enabled = excluded.automatic_enabled",
                    [enabled],
                ).map(|_| ()).map_err(Into::into);
                if result.is_ok() {
                    self.diagnostic_recording_enabled
                        .store(enabled, Ordering::Release);
                }
                let _ = reply.send(result);
            }
            Command::SaveRideAutostartEnabled { enabled, reply } => {
                let result = connection.execute(
                    "INSERT INTO ride_recording_preferences (id, autostart_enabled) VALUES (1, ?1)
                     ON CONFLICT(id) DO UPDATE SET autostart_enabled = excluded.autostart_enabled",
                    [enabled],
                ).map(|_| ()).map_err(Into::into);
                let _ = reply.send(result);
            }
            Command::SavePhoneAlarmPreferences {
                device_identity,
                preferences,
                reply,
            } => {
                let _ = reply.send(save_phone_alarm_preferences(
                    connection,
                    &device_identity,
                    preferences,
                ));
            }
            Command::PhoneAlarmPreferences {
                device_identity,
                reply,
            } => {
                let _ = reply.send(phone_alarm_preferences(connection, &device_identity));
            }
            Command::RecordMusicEvent {
                ride_id,
                event,
                reply,
            } => {
                let _ = reply.send(record_music_event(connection, ride_id, &event));
            }
            Command::MusicHistory { ride_id, reply } => {
                let _ = reply.send(music_history(connection, ride_id));
            }
            Command::MusicHistoryWithState { ride_id, reply } => {
                let _ = reply.send(music_history_with_state(connection, ride_id));
            }
            Command::SaveMusicHistoryPolicy {
                ride_id,
                policy,
                reply,
            } => {
                let _ = reply.send(save_music_history_policy(connection, ride_id, policy));
            }
            Command::SaveMusicEvent {
                ride_id,
                policy,
                sequence,
                event,
                reply,
            } => {
                let _ = reply.send(save_music_event(
                    connection, ride_id, policy, sequence, &event,
                ));
            }
            Command::DeleteMusicHistory { ride_id, reply } => {
                let _ = reply.send(delete_music_history(connection, ride_id));
            }
            Command::DeleteSpotifyMusicHistory { reply } => {
                let _ = reply.send(super::music_privacy::delete_spotify_music_history(
                    connection,
                ));
            }
            Command::MusicEvents { ride_id, reply } => {
                let _ = reply.send(music_events(connection, ride_id));
            }
            Command::MusicHistoryPolicy { ride_id, reply } => {
                let _ = reply.send(music_history_policy(connection, ride_id));
            }
            Command::MusicHistoryState { ride_id, reply } => {
                let _ = reply.send(music_history_state(connection, ride_id));
            }
            Command::SaveVoltageSagModel {
                device_identity,
                model,
                reply,
            } => {
                let _ = reply.send(save_voltage_sag_model(connection, &device_identity, model));
            }
            Command::VoltageSagModel {
                device_identity,
                reply,
            } => {
                let _ = reply.send(voltage_sag_model(connection, &device_identity));
            }
            Command::RemoveVoltageSagModel {
                device_identity,
                deleted_at_milliseconds,
                reply,
            } => {
                let _ = reply.send(remove_voltage_sag_model(
                    connection,
                    &device_identity,
                    deleted_at_milliseconds,
                ));
            }
            Command::ReconcileVoltageSagModel {
                device_identity,
                legacy,
                now_milliseconds,
                reply,
            } => {
                let _ = reply.send(reconcile_voltage_sag_model(
                    connection,
                    &device_identity,
                    legacy,
                    now_milliseconds,
                ));
            }
            Command::DefaultMusicHistoryPolicy { reply } => {
                let _ = reply.send(default_music_history_policy(connection));
            }
            Command::SaveDefaultMusicHistoryPolicy { policy, reply } => {
                let _ = reply.send(save_default_music_history_policy(connection, policy));
            }
            Command::ImportLegacyDefaultMusicHistoryPolicy { policy, reply } => {
                let _ = reply.send(import_legacy_default_music_history_policy(
                    connection, policy,
                ));
            }
            Command::AutoConnectEnabled { reply } => {
                let _ = reply.send(auto_connect_enabled(connection));
            }
            Command::SaveAutoConnectEnabled { enabled, reply } => {
                let _ = reply.send(save_auto_connect_enabled(connection, enabled));
            }
            Command::ImportLegacyAutoConnectEnabled { enabled, reply } => {
                let _ = reply.send(import_legacy_auto_connect_enabled(connection, enabled));
            }
            Command::ShareRoutePrivacyRadiusM { reply } => {
                let _ = reply.send(share_route_privacy_radius_m(connection));
            }
            Command::SaveShareRoutePrivacyRadiusM { radius_m, reply } => {
                let _ = reply.send(save_share_route_privacy_radius_m(connection, radius_m));
            }
            Command::ImportLegacyShareRoutePrivacyRadiusM { radius_m, reply } => {
                let _ = reply.send(import_legacy_share_route_privacy_radius_m(
                    connection, radius_m,
                ));
            }
            Command::MusicSelectedProvider { reply } => {
                let _ = reply.send(music_selected_provider(connection));
            }
            Command::SaveMusicSelectedProvider { provider, reply } => {
                let _ = reply.send(save_music_selected_provider(connection, provider));
            }
            Command::ImportLegacyMusicSelectedProvider { provider, reply } => {
                let _ = reply.send(import_legacy_music_selected_provider(
                    connection,
                    provider.as_deref(),
                ));
            }
            Command::MusicMonitoringEnabled { reply } => {
                let _ = reply.send(music_monitoring_enabled(connection));
            }
            Command::SaveMusicMonitoringEnabled { enabled, reply } => {
                let _ = reply.send(save_music_monitoring_enabled(connection, enabled));
            }
            Command::ImportLegacyMusicMonitoringEnabled { enabled, reply } => {
                let _ = reply.send(import_legacy_music_monitoring_enabled(connection, enabled));
            }
            Command::SpotifyMonitoringOptOut { reply } => {
                let _ = reply.send(spotify_monitoring_opt_out(connection));
            }
            Command::SaveSpotifyMonitoringOptOut { opted_out, reply } => {
                let _ = reply.send(save_spotify_monitoring_opt_out(connection, opted_out));
            }
            Command::ImportLegacySpotifyMonitoringOptOut { opted_out, reply } => {
                let _ = reply.send(import_legacy_spotify_monitoring_opt_out(
                    connection, opted_out,
                ));
            }
            Command::RgbLightingAccessoryStoreBytes { reply } => {
                let _ = reply.send(rgb_lighting_accessory_store_bytes(connection));
            }
            Command::SaveRgbLightingAccessoryStoreBytes { bytes, reply } => {
                let _ = reply.send(save_rgb_lighting_accessory_store_bytes(connection, &bytes));
            }
            Command::ImportLegacyRgbLightingAccessoryStoreBytes { bytes, reply } => {
                let _ = reply.send(import_legacy_rgb_lighting_accessory_store_bytes(
                    connection, &bytes,
                ));
            }
            Command::SaveRideSessionMarker { marker, reply } => {
                let _ = reply.send(save_ride_session_marker(connection, &marker));
            }
            Command::RideSessionMarker { reply } => {
                let _ = reply.send(ride_session_marker(connection));
            }
            Command::ClearRideSessionMarker { reply } => {
                let _ = reply.send(clear_ride_session_marker(connection));
            }
            Command::PevcapImportLookup { digest, reply } => {
                let _ = reply.send(pevcap_import_receipt(connection, &digest, true));
            }
            Command::BeginPevcapImport {
                digest,
                managed_path,
                outcome,
                created_at_ms,
                reply,
            } => {
                let _ = reply.send(begin_pevcap_import(
                    connection,
                    &digest,
                    &managed_path,
                    outcome,
                    created_at_ms,
                ));
            }
            Command::AppendPevcapLocationBatch {
                ride_id,
                samples,
                reply,
            } => {
                let _ = reply.send(append_pevcap_location_batch(connection, ride_id, &samples));
            }
            Command::FinishPevcapImport { completion, reply } => {
                let result = finish_pevcap_import(connection, &completion);
                #[cfg(test)]
                if DROP_NEXT_PEVCAP_FINISH_RESPONSE.swap(false, Ordering::AcqRel) {
                    drop(reply);
                } else {
                    let _ = reply.send(result);
                }
                #[cfg(not(test))]
                let _ = reply.send(result);
            }
            Command::AbortPevcapImport {
                digest,
                ride_id,
                reply,
            } => {
                let _ = reply.send(abort_pevcap_import(connection, &digest, ride_id));
            }
            Command::CreateTrail { name, reply } => {
                let _ = reply.send(create_trail(connection, spatial_schema, &name));
            }
            Command::AppendTrailSegment {
                trail_id,
                sequence,
                start,
                end,
                reply,
            } => {
                let _ = reply.send(append_trail_segment(
                    connection,
                    spatial_schema,
                    trail_id,
                    sequence,
                    start,
                    end,
                ));
            }
            Command::TrailSegmentsInBounds {
                bounds,
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(trail_segments_in_bounds(
                    connection,
                    spatial_schema,
                    bounds,
                    cursor,
                    limit,
                ));
            }
            Command::Charging(command) => {
                super::charging::execute(connection, spatial_schema, command);
            }
            Command::CreateMapPoint {
                name,
                coordinate,
                reply,
            } => {
                let _ = reply.send(create_map_point(
                    connection,
                    spatial_schema,
                    &name,
                    coordinate,
                ));
            }
            Command::MapPointsInBounds {
                bounds,
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(map_points_in_bounds(
                    connection,
                    spatial_schema,
                    bounds,
                    cursor,
                    limit,
                ));
            }
            Command::RebuildSpatialIndexes { reply } => {
                let _ = reply.send(rebuild_spatial_indexes(connection, spatial_schema));
            }
            Command::Backup { destination, reply } => {
                let _ = reply.send(backup(connection, &destination));
            }
            Command::ExportRideJson {
                ride_id,
                destination,
                reply,
            } => {
                let _ = reply.send(export_ride_json(connection, ride_id, &destination));
            }
            Command::Transition {
                ride_id,
                event,
                occurred_at_ms,
                monotonic_at_ms,
                last_telemetry_at_ms,
                reply,
            } => {
                let result = transition_ride_with_telemetry(
                    connection,
                    ride_id,
                    event,
                    occurred_at_ms,
                    monotonic_at_ms,
                    last_telemetry_at_ms,
                );
                let _ = reply.send(result);
            }
            Command::AppendLocation {
                ride_id,
                sample,
                segment_id,
                telemetry_state,
                reply,
            } => {
                let _ = reply.send(append_location(
                    connection,
                    ride_id,
                    sample,
                    segment_id,
                    telemetry_state,
                ));
            }
            Command::AppendLocationAsync {
                ride_id,
                sample,
                segment_id,
                start_reason,
                telemetry_state,
                moving_time_observation,
                latest_vehicle_moving_time_observation,
                inactivity_evidence,
                reply,
            } => {
                let _ = reply.send(append_location_with_moving_time(
                    connection,
                    ride_id,
                    sample,
                    segment_id,
                    telemetry_state,
                    SegmentStartReasonInput::Recorded(start_reason),
                    moving_time_observation,
                    latest_vehicle_moving_time_observation,
                    inactivity_evidence,
                ));
            }
            #[cfg(test)]
            Command::AppendLocationWithWorkerGate {
                ride_id,
                sample,
                segment_id,
                telemetry_state,
                entered,
                release,
                reply,
            } => {
                let _ = entered.send(());
                let _ = release.recv();
                let result = append_location_with_result(
                    connection,
                    ride_id,
                    sample,
                    segment_id,
                    telemetry_state,
                    SegmentStartReasonInput::Infer,
                );
                let _ = reply.send(result);
            }
            #[cfg(test)]
            Command::AppendLocationWithWorkerFailure { entered, reply } => {
                worker_alive.store(false, Ordering::Release);
                let _ = entered.send(());
                drop(reply);
                return ControlFlow::Break(());
            }
            Command::RecordRideMeasurement { sample, reply } => {
                let _ = reply.send(super::ride_measurements::record_sample(connection, &sample));
            }
            Command::RecordRideMeasurementAsync { sample } => {
                let _ = super::ride_measurements::record_sample(connection, &sample);
            }
            Command::Summary { ride_id, reply } => {
                let _ = reply.send(load_summary(connection, ride_id));
            }
            Command::SummaryWithDuration { ride_id, reply } => {
                let _ = reply.send(load_summary_with_duration(connection, ride_id));
            }
            Command::FindRide { ride_id, reply } => {
                let _ = reply.send(find_ride(connection, ride_id));
            }
            Command::FindRideFiltered {
                ride_id,
                query,
                reply,
            } => {
                let _ = reply.send(find_ride_filtered(connection, ride_id, &query));
            }
            Command::NewestRecoverableRide { reply } => {
                let _ = reply.send(newest_recoverable_ride(connection));
            }
            Command::RideInactivityEvidence { ride_id, reply } => {
                let _ = reply.send(super::ride_inactivity::read(connection, ride_id));
            }
            Command::ObserveRideAppPresence {
                ride_id,
                order,
                presence,
                observed_at,
                reply,
            } => {
                let _ = reply.send(super::ride_inactivity::observe_app_presence(
                    connection,
                    ride_id,
                    order,
                    presence,
                    observed_at,
                ));
            }
            Command::ObserveVerifiedDeviceSeen {
                ride_id,
                observed_at,
                reply,
            } => {
                let _ = reply.send(super::ride_inactivity::observe_verified_device_seen(
                    connection,
                    ride_id,
                    observed_at,
                ));
            }
            Command::RestoreSnapshot { reply } => {
                let _ = reply.send(load_ride_restore_snapshot(connection));
            }
            Command::ListRides {
                cursor,
                limit,
                query,
                reply,
            } => {
                let _ = reply.send(list_rides(connection, cursor, limit, &query));
            }
            Command::ProjectHistoryContext {
                query,
                selected_ride,
                budget,
                viewport,
                privacy,
                cancellation,
                reply,
            } => {
                cancellation.install_interrupt(connection.get_interrupt_handle());
                let result = project_history_context(
                    connection,
                    &query,
                    selected_ride,
                    budget,
                    viewport,
                    privacy,
                    &cancellation,
                );
                #[cfg(test)]
                connection
                    .progress_handler(0, None::<fn() -> bool>)
                    .expect("SQLite progress handler hook installs");
                cancellation.clear_interrupt();
                let _ = reply.send(result);
            }
            Command::ListRideHistoryVehicleOptions { reply } => {
                let _ = reply.send(list_ride_history_vehicle_options(connection));
            }
            Command::RoutePoints {
                ride_id,
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(route_points(connection, ride_id, cursor, limit));
            }
            Command::ProjectRoutePoints {
                ride_id,
                viewport,
                budget,
                privacy,
                cancellation,
                reply,
            } => {
                if let Some(cancellation) = cancellation.as_ref() {
                    cancellation.install_interrupt(connection.get_interrupt_handle());
                }
                let result = project_route_points(
                    connection,
                    ride_id,
                    viewport,
                    budget,
                    privacy,
                    cancellation.as_ref(),
                );
                #[cfg(test)]
                connection
                    .progress_handler(0, None::<fn() -> bool>)
                    .expect("SQLite progress handler hook installs");
                if let Some(cancellation) = cancellation.as_ref() {
                    cancellation.clear_interrupt();
                }
                let _ = reply.send(result);
            }
            #[cfg(test)]
            Command::InstallRouteProjectionTestGate {
                entered,
                release,
                reply,
            } => {
                install_sqlite_progress_gate(connection, entered, release);
                let _ = reply.send(Ok(()));
            }
            #[cfg(test)]
            Command::StopForTest { reply } => {
                worker_alive.store(false, Ordering::Release);
                let _ = reply.send(Ok(()));
                return ControlFlow::Break(());
            }
            Command::RideCheckpoint { reply } => {
                let _ = reply.send(Ok(()));
            }
            Command::CheckpointStationaryLocationObservation { checkpoint, reply } => {
                let _ = reply.send(checkpoint_stationary_location_observation(
                    connection, checkpoint,
                ));
            }
            Command::CheckpointLocationObservation { checkpoint, reply } => {
                let _ = reply.send(checkpoint_location_observation(connection, checkpoint));
            }
            Command::Shutdown { reply } => {
                worker_alive.store(false, Ordering::Release);
                let _ = reply.send(Ok(()));
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    fn stop(&self) {
        self.worker_alive.store(false, Ordering::Release);
    }
}

#[cfg(test)]
fn install_sqlite_progress_gate(
    connection: &mut Connection,
    entered: SyncSender<()>,
    release: Receiver<()>,
) {
    let first_progress_callback = Arc::new(AtomicBool::new(true));
    let callback_is_first = Arc::clone(&first_progress_callback);
    connection
        .progress_handler(
            1,
            Some(move || {
                if callback_is_first.swap(false, Ordering::AcqRel) && entered.send(()).is_ok() {
                    let _ = release.recv();
                }
                false
            }),
        )
        .expect("SQLite progress handler hook installs");
}

#[cfg(test)]
mod normalization_busy_timeout_tests {
    use super::{DatabaseWorker, SpatialSchemaState};
    use crate::storage::{self, normalization::BatchState};
    use rusqlite::Connection;
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::time::{Duration, Instant};

    #[test]
    fn runnable_maintenance_drains_without_artificial_waits_but_blocked_work_backs_off() {
        assert_eq!(
            super::maintenance_idle_delay(BatchState::Pending),
            Duration::ZERO
        );
        assert_eq!(
            super::maintenance_idle_delay(BatchState::Deferred),
            Duration::from_secs(1)
        );
        assert_eq!(
            super::maintenance_idle_delay(BatchState::Finished),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn worker_normalization_yields_to_writer_and_restores_busy_timeout() {
        let directory = tempfile::tempdir().unwrap();
        let database_path = directory.path().join("worker-busy-normalization.sqlite");
        let mut connection = Connection::open(&database_path).unwrap();
        storage::configure_connection(&mut connection, &database_path).unwrap();
        let original_busy_timeout: i64 = connection
            .pragma_query_value(None, "busy_timeout", |row| row.get(0))
            .unwrap();
        assert_eq!(original_busy_timeout, 5_000);

        let lock = Connection::open(&database_path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let worker_alive = AtomicBool::new(true);
        let maintenance_demand = std::sync::Arc::new(AtomicU64::new(0));
        let diagnostic_recording_enabled = AtomicBool::new(false);
        let mut worker = DatabaseWorker {
            connection,
            database_path,
            legacy_artifact_scan: None,
            capture_cleanup_cursor: None,
            spatial_schema: SpatialSchemaState::Uninitialized,
            worker_alive: &worker_alive,
            maintenance_demand: &maintenance_demand,
            diagnostic_recording_enabled: &diagnostic_recording_enabled,
        };

        let started = Instant::now();
        assert_eq!(
            worker.normalize_maintenance_batch(),
            BatchState::Deferred,
            "the actual worker maintenance entrypoint defers on the competing lock"
        );
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "a queued database command does not wait through the normal busy timeout"
        );
        let restored_busy_timeout: i64 = worker
            .connection
            .pragma_query_value(None, "busy_timeout", |row| row.get(0))
            .unwrap();
        assert_eq!(restored_busy_timeout, original_busy_timeout);
        assert_eq!(
            worker
                .connection
                .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
        lock.execute_batch("ROLLBACK").unwrap();
    }
}
