//! Snapshot acceptance policy for the native live-ride presentation.

use crate::MobileRideLifecycleStateDto;

/// Kind of snapshot being considered by the live Ride model.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileLiveRideSnapshotUpdateDto {
    /// A snapshot delivered by normal recording observation or a location decision.
    Snapshot,
    /// A snapshot returned by the periodic duration refresh.
    DurationRefresh,
}

/// Rust's acceptance and route-progress decision for one live-ride snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveRideSnapshotPolicyDto {
    /// Whether the incoming snapshot is still valid for its caller.
    pub accepted: bool,
    /// Whether a new route projection should be requested for this snapshot.
    pub route_progress_changed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileLiveRideCursorDto {
    pub ride_id: String,
    pub revision: u64,
    pub point_count: u64,
    pub duration_milliseconds: Option<u64>,
    pub state: MobileRideLifecycleStateDto,
}

/// A paused ride needs telemetry health updates only while its map is visible.
#[uniffi::export]
#[must_use]
pub fn mobile_live_ride_refresh_enabled(
    state: Option<MobileRideLifecycleStateDto>,
    scene_active: bool,
    map_visible: bool,
) -> bool {
    scene_active
        && state.is_some_and(|state| {
            super::mobile_ride_is_open(state)
                && (state != MobileRideLifecycleStateDto::Paused || map_visible)
        })
}

/// Decide whether a live snapshot may replace the current one and whether route progress changed.
///
/// Equal revisions are accepted only for the same ride. A larger revision may identify a
/// replacement ride. Duration reads additionally have to belong to the current visible lifecycle;
/// the caller supplies native scene and map visibility because those are presentation lifetimes.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI exports own record values"
)]
pub fn mobile_live_ride_snapshot_policy(
    current: Option<MobileLiveRideCursorDto>,
    next: MobileLiveRideCursorDto,
    update: MobileLiveRideSnapshotUpdateDto,
    scene_active: bool,
    map_visible: bool,
) -> MobileLiveRideSnapshotPolicyDto {
    let same_ride = current.as_ref().is_some_and(|c| c.ride_id == next.ride_id);
    let revision_is_current = current
        .as_ref()
        .is_none_or(|c| next.revision > c.revision || (same_ride && next.revision == c.revision));
    let accepted = revision_is_current
        && match update {
            MobileLiveRideSnapshotUpdateDto::Snapshot => true,
            MobileLiveRideSnapshotUpdateDto::DurationRefresh => {
                // The timer may observe a pause, but only a recording event can
                // resume, replace or start a ride.
                let state = current.as_ref().map(|c| c.state);
                same_ride
                    && mobile_live_ride_refresh_enabled(state, scene_active, map_visible)
                    && mobile_live_ride_refresh_enabled(Some(next.state), scene_active, map_visible)
                    && (state != Some(MobileRideLifecycleStateDto::Paused)
                        || next.state == MobileRideLifecycleStateDto::Paused)
            }
        };
    MobileLiveRideSnapshotPolicyDto {
        accepted,
        route_progress_changed: !same_ride
            || current.is_some_and(|c| c.point_count != next.point_count),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MobileLiveRideSnapshotUpdateDto::{DurationRefresh, Snapshot},
        *,
    };

    fn decide(
        current: Option<(&str, u64, u64, MobileRideLifecycleStateDto)>,
        next: (&str, u64, u64, MobileRideLifecycleStateDto),
        update: MobileLiveRideSnapshotUpdateDto,
        scene_active: bool,
        map_visible: bool,
    ) -> MobileLiveRideSnapshotPolicyDto {
        let cursor =
            |(id, revision, point_count, state): (&str, u64, u64, MobileRideLifecycleStateDto)| {
                MobileLiveRideCursorDto {
                    ride_id: id.to_owned(),
                    revision,
                    point_count,
                    duration_milliseconds: None,
                    state,
                }
            };
        mobile_live_ride_snapshot_policy(
            current.map(cursor),
            cursor(next),
            update,
            scene_active,
            map_visible,
        )
    }

    #[test]
    fn first_snapshot_and_newer_replacement_ride_are_accepted_as_progress() {
        let first = decide(
            None,
            ("ride-a", 1, 0, MobileRideLifecycleStateDto::Active),
            Snapshot,
            false,
            false,
        );
        assert_eq!(
            first,
            MobileLiveRideSnapshotPolicyDto {
                accepted: true,
                route_progress_changed: true
            }
        );

        let replacement = decide(
            Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active)),
            ("ride-b", 9, 0, MobileRideLifecycleStateDto::Active),
            Snapshot,
            false,
            false,
        );
        assert_eq!(
            replacement,
            MobileLiveRideSnapshotPolicyDto {
                accepted: true,
                route_progress_changed: true
            }
        );
    }

    #[test]
    fn stale_and_equal_revision_cross_ride_snapshots_are_rejected() {
        for (ride_id, revision) in [("ride-a", 7), ("ride-b", 8)] {
            let result = decide(
                Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active)),
                (ride_id, revision, 5, MobileRideLifecycleStateDto::Active),
                Snapshot,
                true,
                true,
            );
            assert!(!result.accepted, "ride={ride_id} revision={revision}");
        }
    }

    #[test]
    fn equal_revision_same_ride_accepts_but_point_count_controls_route_progress() {
        let unchanged = decide(
            Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active)),
            ("ride-a", 8, 4, MobileRideLifecycleStateDto::Active),
            Snapshot,
            true,
            true,
        );
        assert_eq!(
            unchanged,
            MobileLiveRideSnapshotPolicyDto {
                accepted: true,
                route_progress_changed: false
            }
        );

        let progress = decide(
            Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active)),
            ("ride-a", 9, 5, MobileRideLifecycleStateDto::Active),
            Snapshot,
            true,
            true,
        );
        assert_eq!(
            progress,
            MobileLiveRideSnapshotPolicyDto {
                accepted: true,
                route_progress_changed: true
            }
        );
    }

    #[test]
    fn duration_refresh_requires_current_scene_and_eligible_lifecycle() {
        let active = Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active));
        assert!(
            decide(
                active,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Active),
                DurationRefresh,
                true,
                false
            )
            .accepted
        );
        assert!(
            !decide(
                active,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Paused),
                DurationRefresh,
                true,
                false
            )
            .accepted
        );
        assert!(
            decide(
                active,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Paused),
                DurationRefresh,
                true,
                true
            )
            .accepted
        );
        assert!(
            !decide(
                active,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Active),
                DurationRefresh,
                false,
                true
            )
            .accepted
        );
    }

    #[test]
    fn duration_refresh_does_not_resume_a_paused_ride_or_change_ride_identity() {
        let paused = Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Paused));
        assert!(
            !decide(
                paused,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Paused),
                DurationRefresh,
                true,
                false
            )
            .accepted
        );
        assert!(
            !decide(
                paused,
                ("ride-a", 9, 4, MobileRideLifecycleStateDto::Active),
                DurationRefresh,
                true,
                true
            )
            .accepted
        );
        let active = Some(("ride-a", 8, 4, MobileRideLifecycleStateDto::Active));
        assert!(
            !decide(
                active,
                ("ride-b", 9, 0, MobileRideLifecycleStateDto::Active),
                DurationRefresh,
                true,
                true
            )
            .accepted
        );
    }

    #[test]
    fn timer_cannot_start_or_revive_a_ride() {
        use MobileRideLifecycleStateDto::{Active, Stopped};
        for current in [None, Some(("ride-a", 9, 4, Stopped))] {
            assert!(
                !decide(
                    current,
                    ("ride-a", 10, 4, Active),
                    DurationRefresh,
                    true,
                    true
                )
                .accepted
            );
        }
    }
}
