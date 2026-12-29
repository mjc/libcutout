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

/// Decide whether a live snapshot may replace the current one and whether route progress changed.
///
/// Equal revisions are accepted only for the same ride. A larger revision may identify a
/// replacement ride. Duration reads additionally have to belong to the current visible lifecycle;
/// the caller supplies native scene and map visibility because those are presentation lifetimes.
#[uniffi::export]
#[must_use]
pub fn mobile_live_ride_snapshot_policy(
    current_ride_id: Option<String>,
    current_revision: Option<u64>,
    current_point_count: Option<u64>,
    current_state: Option<MobileRideLifecycleStateDto>,
    next_ride_id: String,
    next_revision: u64,
    next_point_count: u64,
    next_state: MobileRideLifecycleStateDto,
    update: MobileLiveRideSnapshotUpdateDto,
    scene_active: bool,
    map_visible: bool,
) -> MobileLiveRideSnapshotPolicyDto {
    let revision_is_current = match current_revision {
        None => true,
        Some(revision) if next_revision < revision => false,
        Some(revision) if next_revision == revision => {
            current_ride_id.as_deref() == Some(next_ride_id.as_str())
        }
        Some(_) => true,
    };

    let duration_refresh_is_current = match update {
        MobileLiveRideSnapshotUpdateDto::Snapshot => true,
        MobileLiveRideSnapshotUpdateDto::DurationRefresh => {
            let next_duration_state = next_state == MobileRideLifecycleStateDto::Active
                || (next_state == MobileRideLifecycleStateDto::Paused && map_visible);
            let current_pause_allows_refresh =
                current_state != Some(MobileRideLifecycleStateDto::Paused) || map_visible;
            // A duration read may observe a pause that happened while it was in flight, but it
            // must not revive a ride that was already paused when the read was requested.
            let paused_ride_is_not_resumed = !(current_state
                == Some(MobileRideLifecycleStateDto::Paused)
                && next_state == MobileRideLifecycleStateDto::Active);
            let refresh_preserves_ride = current_ride_id
                .as_deref()
                .map_or(true, |ride_id| ride_id == next_ride_id);

            scene_active
                && current_pause_allows_refresh
                && next_duration_state
                && paused_ride_is_not_resumed
                && refresh_preserves_ride
        }
    };

    MobileLiveRideSnapshotPolicyDto {
        accepted: revision_is_current && duration_refresh_is_current,
        route_progress_changed: current_ride_id.as_deref() != Some(next_ride_id.as_str())
            || current_point_count != Some(next_point_count),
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
        mobile_live_ride_snapshot_policy(
            current.map(|(ride_id, _, _, _)| ride_id.to_owned()),
            current.map(|(_, revision, _, _)| revision),
            current.map(|(_, _, point_count, _)| point_count),
            current.map(|(_, _, _, state)| state),
            next.0.to_owned(),
            next.1,
            next.2,
            next.3,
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
}
