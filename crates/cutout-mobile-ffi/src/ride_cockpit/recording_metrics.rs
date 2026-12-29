//! Shared open-recording eligibility and trip distance fallback decisions for iOS and Android.

use std::sync::Arc;

use crate::{
    MobileHorizonOperatingTrackerHandle, MobileRideLifecycleStateDto,
    ride_activity_work::recording_matches_connected_vehicle,
};

/// Which native ride snapshot owns the current recording presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideRecordingSourceDto {
    Displayed,
    Command,
}

/// Choose the authoritative recording snapshot when native presentation and command reads race.
///
/// A newer revision wins. Equal revisions preserve command-read duration precedence only when
/// the same ride is in the same open state in both snapshots.
#[uniffi::export]
#[must_use]
pub fn mobile_choose_ride_recording_source(
    displayed: Option<crate::MobileLiveRideCursorDto>,
    command: Option<crate::MobileLiveRideCursorDto>,
) -> Option<MobileRideRecordingSourceDto> {
    match (displayed, command) {
        (None, None) => None,
        (Some(_), None) => Some(MobileRideRecordingSourceDto::Displayed),
        (None, Some(_)) => Some(MobileRideRecordingSourceDto::Command),
        (Some(displayed), Some(command)) => {
            if command.revision > displayed.revision {
                return Some(MobileRideRecordingSourceDto::Command);
            }
            if command.revision < displayed.revision {
                return Some(MobileRideRecordingSourceDto::Displayed);
            }

            let same_open_ride = command.ride_id == displayed.ride_id
                && mobile_ride_is_open(command.state)
                && command.state == displayed.state;
            let command_has_longer_duration = command.duration_milliseconds.unwrap_or_default()
                > displayed.duration_milliseconds.unwrap_or_default();
            if same_open_ride && command_has_longer_duration {
                Some(MobileRideRecordingSourceDto::Command)
            } else {
                Some(MobileRideRecordingSourceDto::Displayed)
            }
        }
    }
}

/// A GPS-only activity has no connected vehicle to match. A vehicle
/// activity must never reuse a different vehicle's recording statistics.
#[uniffi::export]
#[must_use]
pub fn mobile_live_activity_recording_eligible(
    input: MobileRideRecordingMetricsInputDto,
    has_vehicle_identity: bool,
) -> bool {
    if input.is_demo || !has_vehicle_identity {
        return input
            .recording
            .is_some_and(|r| mobile_ride_is_open(r.state));
    }
    mobile_project_ride_recording_metrics(input, None).recording_eligible
}

/// Recording fields required to evaluate dashboard/Watch eligibility and trip distance.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideRecordingInputDto {
    pub state: MobileRideLifecycleStateDto,
    pub associated_vehicle: Option<String>,
    pub point_count: u64,
    pub distance_millimetres: Option<u64>,
    pub duration_milliseconds: Option<u64>,
}

/// Inputs for projecting open-recording eligibility and trip distance fallback decisions.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideRecordingMetricsInputDto {
    pub connected_platform_id: Option<String>,
    pub recording: Option<MobileRideRecordingInputDto>,
    pub is_demo: bool,
    pub demo_dropout: bool,
    pub demo_trip_distance_mm: Option<u64>,
    pub board_trip_distance_mm: Option<u64>,
    pub telemetry_fresh: bool,
}

/// Rust-owned recording eligibility and trip distance decisions shared across platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileRideRecordingMetricsProjectionDto {
    /// True only outside demo mode when the recording is open and matches the connected vehicle.
    pub recording_eligible: bool,
    /// Duration of the eligible open recording when reported.
    pub recording_duration_ms: Option<u64>,
    /// Trip distance from the active demo (unless dropped out) or an eligible recording with points.
    pub recording_trip_distance_mm: Option<u64>,
    /// Resolved trip distance: isolated demo trip, else eligible recording with points,
    /// else fresh board trip, else the attempt-scoped retained value when a tracker is supplied.
    pub trip_distance_mm: Option<u64>,
}

#[uniffi::export]
#[must_use]
pub fn mobile_ride_is_open(state: MobileRideLifecycleStateDto) -> bool {
    match state {
        MobileRideLifecycleStateDto::Active | MobileRideLifecycleStateDto::Paused => true,
        _ => false,
    }
}

/// Projects open-recording eligibility and trip distance fallback decisions.
///
/// Reuses `recording_matches_connected_vehicle` for platform identity matching and delegates
/// attempt-scoped retention to `MobileHorizonOperatingTrackerHandle::retain_trip`
/// when `operating_tracker` is supplied.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI records and optional object handles are passed by value"
)]
pub fn mobile_project_ride_recording_metrics(
    input: MobileRideRecordingMetricsInputDto,
    operating_tracker: Option<Arc<MobileHorizonOperatingTrackerHandle>>,
) -> MobileRideRecordingMetricsProjectionDto {
    let eligible_recording = if input.is_demo {
        None
    } else {
        input
            .connected_platform_id
            .as_deref()
            .zip(input.recording.as_ref())
            .filter(|(connected, recording)| {
                mobile_ride_is_open(recording.state)
                    && recording_matches_connected_vehicle(
                        recording.associated_vehicle.clone(),
                        (*connected).to_owned(),
                    )
            })
            .map(|(_, recording)| recording)
    };

    let recording_eligible = eligible_recording.is_some();
    let recording_duration_ms = eligible_recording.and_then(|r| r.duration_milliseconds);
    let recorded_distance_mm =
        eligible_recording.and_then(|r| r.distance_millimetres.filter(|_| r.point_count > 0));

    let recording_trip_distance_mm = if input.is_demo {
        input.demo_trip_distance_mm.filter(|_| !input.demo_dropout)
    } else {
        recorded_distance_mm
    };

    let distance = if input.is_demo {
        input.demo_trip_distance_mm
    } else {
        recorded_distance_mm.or(input
            .board_trip_distance_mm
            .filter(|_| input.telemetry_fresh))
    };
    let trip_distance_mm = operating_tracker.map_or(distance, |tracker| {
        tracker.retain_trip(distance, input.is_demo)
    });

    MobileRideRecordingMetricsProjectionDto {
        recording_eligible,
        recording_duration_ms,
        recording_trip_distance_mm,
        trip_distance_mm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MobileConnectionAttemptTokenDto, MobileHorizonConnectionConditionDto,
        MobileHorizonOperatingInputDto, MobileVehicleKindDto,
    };

    fn recording(
        state: MobileRideLifecycleStateDto,
        associated_vehicle: Option<&str>,
        point_count: u64,
        distance_millimetres: Option<u64>,
        duration_milliseconds: Option<u64>,
    ) -> MobileRideRecordingInputDto {
        MobileRideRecordingInputDto {
            state,
            associated_vehicle: associated_vehicle.map(str::to_owned),
            point_count,
            distance_millimetres,
            duration_milliseconds,
        }
    }

    fn base_input(
        connected_platform_id: Option<&str>,
        recording: Option<MobileRideRecordingInputDto>,
    ) -> MobileRideRecordingMetricsInputDto {
        MobileRideRecordingMetricsInputDto {
            connected_platform_id: connected_platform_id.map(str::to_owned),
            recording,
            is_demo: false,
            demo_dropout: false,
            demo_trip_distance_mm: None,
            board_trip_distance_mm: None,
            telemetry_fresh: true,
        }
    }

    fn operating_input() -> MobileHorizonOperatingInputDto {
        MobileHorizonOperatingInputDto {
            condition: MobileHorizonConnectionConditionDto::Live,
            vehicle_kind: MobileVehicleKindDto::Onewheel,
            charge_mode: None,
            operating_state: None,
            speed_mm_per_s: Some(0),
            power_milliwatts: None,
            battery_percent: Some(50),
            is_refloat_package: false,
            footpad_active: false,
        }
    }

    fn source_candidate(
        ride_id: &str,
        revision: u64,
        state: MobileRideLifecycleStateDto,
        duration_milliseconds: Option<u64>,
    ) -> crate::MobileLiveRideCursorDto {
        crate::MobileLiveRideCursorDto {
            ride_id: ride_id.to_owned(),
            revision,
            point_count: 0,
            state,
            duration_milliseconds,
        }
    }

    #[test]
    fn recording_source_rejects_late_reads_and_accepts_newer_replacements() {
        let displayed =
            source_candidate("ride-b", 8, MobileRideLifecycleStateDto::Active, Some(20));
        let late_read =
            source_candidate("ride-a", 7, MobileRideLifecycleStateDto::Active, Some(90));
        // Even a longer old-ride read cannot replace the newer displayed revision.
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed.clone()), Some(late_read)),
            Some(MobileRideRecordingSourceDto::Displayed)
        );

        let replacement =
            source_candidate("ride-c", 10, MobileRideLifecycleStateDto::Active, Some(1));
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed), Some(replacement)),
            Some(MobileRideRecordingSourceDto::Command)
        );
    }

    #[test]
    fn recording_source_handles_missing_candidates_and_equal_revision_ties() {
        let command = source_candidate("ride-a", 4, MobileRideLifecycleStateDto::Active, Some(80));
        assert_eq!(
            mobile_choose_ride_recording_source(None, Some(command.clone())),
            Some(MobileRideRecordingSourceDto::Command)
        );
        assert_eq!(mobile_choose_ride_recording_source(None, None), None);

        let displayed =
            source_candidate("ride-a", 4, MobileRideLifecycleStateDto::Paused, Some(40));
        // A later elapsed time may not undo a pause at the same revision.
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed.clone()), Some(command)),
            Some(MobileRideRecordingSourceDto::Displayed)
        );
        let command = source_candidate("ride-a", 4, MobileRideLifecycleStateDto::Paused, Some(80));
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed), Some(command)),
            Some(MobileRideRecordingSourceDto::Command)
        );
    }

    #[test]
    fn equal_revision_duration_cannot_revive_a_replacement_or_ended_ride() {
        let displayed =
            source_candidate("ride-b", 7, MobileRideLifecycleStateDto::Active, Some(10));
        let different_ride =
            source_candidate("ride-a", 7, MobileRideLifecycleStateDto::Active, Some(90));
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed.clone()), Some(different_ride)),
            Some(MobileRideRecordingSourceDto::Displayed)
        );

        let ended = source_candidate("ride-b", 7, MobileRideLifecycleStateDto::Stopped, Some(90));
        assert_eq!(
            mobile_choose_ride_recording_source(Some(displayed), Some(ended)),
            Some(MobileRideRecordingSourceDto::Displayed)
        );
    }

    #[test]
    fn open_matching_recording_wins_only_with_points_and_keeps_watch_eligibility_without_points() {
        let with_points = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(10_000),
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Active,
                    Some("wheel-a"),
                    2,
                    Some(161_000),
                    Some(65_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(with_points, None),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: true,
                recording_duration_ms: Some(65_000),
                recording_trip_distance_mm: Some(161_000),
                trip_distance_mm: Some(161_000),
            }
        );

        let paused_no_points = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(10_000),
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Paused,
                    Some("wheel-a"),
                    0,
                    Some(161_000),
                    Some(65_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(paused_no_points, None),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: true,
                recording_duration_ms: Some(65_000),
                recording_trip_distance_mm: None,
                trip_distance_mm: Some(10_000),
            }
        );

        let missing_stats_distance = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(10_000),
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Active,
                    Some("wheel-a"),
                    3,
                    None,
                    Some(65_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(missing_stats_distance, None),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: true,
                recording_duration_ms: Some(65_000),
                recording_trip_distance_mm: None,
                trip_distance_mm: Some(10_000),
            }
        );
    }

    #[test]
    fn non_open_rides_are_ineligible_and_fall_back_to_fresh_board_trip() {
        for state in [
            MobileRideLifecycleStateDto::Draft,
            MobileRideLifecycleStateDto::Stopped,
            MobileRideLifecycleStateDto::Interrupted,
            MobileRideLifecycleStateDto::Discarded,
            MobileRideLifecycleStateDto::Saved,
            MobileRideLifecycleStateDto::Imported,
        ] {
            let input = MobileRideRecordingMetricsInputDto {
                board_trip_distance_mm: Some(12_000),
                ..base_input(
                    Some("wheel-a"),
                    Some(recording(
                        state,
                        Some("wheel-a"),
                        4,
                        Some(161_000),
                        Some(65_000),
                    )),
                )
            };
            assert_eq!(
                mobile_project_ride_recording_metrics(input, None),
                MobileRideRecordingMetricsProjectionDto {
                    recording_eligible: false,
                    recording_duration_ms: None,
                    recording_trip_distance_mm: None,
                    trip_distance_mm: Some(12_000),
                }
            );
        }
    }

    #[test]
    fn mismatched_or_missing_platform_identity_rejects_recording() {
        for (connected, associated) in [
            (Some("wheel-a"), Some("wheel-b")),
            (Some("wheel-a"), None),
            (None, Some("wheel-a")),
            (None, None),
        ] {
            let input = MobileRideRecordingMetricsInputDto {
                board_trip_distance_mm: Some(9_000),
                telemetry_fresh: true,
                ..base_input(
                    connected,
                    Some(recording(
                        MobileRideLifecycleStateDto::Active,
                        associated,
                        5,
                        Some(50_000),
                        Some(30_000),
                    )),
                )
            };
            assert_eq!(
                mobile_project_ride_recording_metrics(input, None),
                MobileRideRecordingMetricsProjectionDto {
                    recording_eligible: false,
                    recording_duration_ms: None,
                    recording_trip_distance_mm: None,
                    trip_distance_mm: Some(9_000),
                }
            );
        }
    }

    #[test]
    fn stale_board_trip_is_omitted_without_tracker_and_retained_for_same_attempt() {
        let tracker = MobileHorizonOperatingTrackerHandle::new();
        let attempt_one = Some(MobileConnectionAttemptTokenDto {
            generation: 1,
            platform_identifier: "wheel-a".to_owned(),
        });
        let attempt_two = Some(MobileConnectionAttemptTokenDto {
            generation: 2,
            platform_identifier: "wheel-a".to_owned(),
        });
        tracker.observe(operating_input(), attempt_one.clone(), 10);

        let stale_board = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(10_000),
            telemetry_fresh: false,
            ..base_input(Some("wheel-a"), None)
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(stale_board.clone(), None).trip_distance_mm,
            None
        );

        let seed_recording = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(10_000),
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Active,
                    Some("wheel-a"),
                    2,
                    Some(80_000),
                    Some(40_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(seed_recording, Some(Arc::clone(&tracker)))
                .trip_distance_mm,
            Some(80_000)
        );
        // Same attempt retains last known trip across stale board sample and ended ride.
        let ended_stale = MobileRideRecordingMetricsInputDto {
            board_trip_distance_mm: Some(90_000),
            telemetry_fresh: false,
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Stopped,
                    Some("wheel-a"),
                    5,
                    Some(99_000),
                    Some(50_000),
                )),
            )
        };
        let retained =
            mobile_project_ride_recording_metrics(ended_stale, Some(Arc::clone(&tracker)));
        assert!(!retained.recording_eligible);
        assert_eq!(retained.recording_trip_distance_mm, None);
        assert_eq!(retained.trip_distance_mm, Some(80_000));

        // New attempt on the same platform clears retained trip.
        tracker.observe(operating_input(), attempt_two, 20);
        assert_eq!(
            mobile_project_ride_recording_metrics(stale_board, Some(tracker)).trip_distance_mm,
            None
        );
    }

    #[test]
    fn demo_mode_isolates_recording_board_and_retained_trip_and_handles_dropout() {
        let tracker = MobileHorizonOperatingTrackerHandle::new();
        let attempt = Some(MobileConnectionAttemptTokenDto {
            generation: 1,
            platform_identifier: "wheel-a".to_owned(),
        });
        tracker.observe(operating_input(), attempt, 10);
        assert_eq!(tracker.retain_trip(Some(80_000), false), Some(80_000));

        let demo_live = MobileRideRecordingMetricsInputDto {
            is_demo: true,
            demo_dropout: false,
            demo_trip_distance_mm: Some(20_000),
            board_trip_distance_mm: Some(50_000),
            telemetry_fresh: true,
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Active,
                    Some("wheel-a"),
                    4,
                    Some(80_000),
                    Some(40_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(demo_live.clone(), Some(Arc::clone(&tracker))),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: false,
                recording_duration_ms: None,
                recording_trip_distance_mm: Some(20_000),
                trip_distance_mm: Some(20_000),
            }
        );

        let demo_dropout = MobileRideRecordingMetricsInputDto {
            demo_dropout: true,
            ..demo_live
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(demo_dropout, Some(Arc::clone(&tracker))),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: false,
                recording_duration_ms: None,
                recording_trip_distance_mm: None,
                trip_distance_mm: Some(20_000),
            }
        );

        let demo_missing = MobileRideRecordingMetricsInputDto {
            is_demo: true,
            demo_dropout: false,
            demo_trip_distance_mm: None,
            board_trip_distance_mm: Some(50_000),
            telemetry_fresh: true,
            ..base_input(
                Some("wheel-a"),
                Some(recording(
                    MobileRideLifecycleStateDto::Active,
                    Some("wheel-a"),
                    4,
                    Some(80_000),
                    Some(40_000),
                )),
            )
        };
        assert_eq!(
            mobile_project_ride_recording_metrics(demo_missing, Some(Arc::clone(&tracker))),
            MobileRideRecordingMetricsProjectionDto {
                recording_eligible: false,
                recording_duration_ms: None,
                recording_trip_distance_mm: None,
                trip_distance_mm: None,
            }
        );
        assert_eq!(tracker.retained_trip_mm(), None);
    }

    #[test]
    fn activity_uses_gps_stats_but_never_another_vehicles_ride() {
        let input = base_input(
            Some("wheel-a"),
            Some(recording(
                MobileRideLifecycleStateDto::Active,
                Some("wheel-b"),
                4,
                Some(800),
                Some(200),
            )),
        );
        assert!(!mobile_live_activity_recording_eligible(
            input.clone(),
            true
        ));
        assert!(mobile_live_activity_recording_eligible(
            input.clone(),
            false
        ));
        assert!(mobile_live_activity_recording_eligible(
            MobileRideRecordingMetricsInputDto {
                is_demo: true,
                ..input
            },
            true
        ));
    }
}
