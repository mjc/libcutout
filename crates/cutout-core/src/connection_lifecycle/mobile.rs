//! Session decisions that survive a transport change or a detached screen.

use crate::VehicleKind;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
enum SelectionLoad {
    #[default]
    Unread,
    Reading,
    Settled,
}

/// One durable selection. A manual write supersedes any outstanding startup read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SavedSelection {
    load: SelectionLoad,
    revision: u64,
}

impl SavedSelection {
    /// Admit one asynchronous read at a time, retrying only after failure.
    pub fn begin(&mut self) -> Option<u64> {
        if self.load != SelectionLoad::Unread {
            return None;
        }
        self.load = SelectionLoad::Reading;
        Some(self.revision)
    }

    /// Return whether the response belongs to an outstanding read.
    pub fn complete(&mut self, revision: u64, success: bool) -> bool {
        if revision != self.revision || self.load != SelectionLoad::Reading {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        self.load = if success {
            SelectionLoad::Settled
        } else {
            SelectionLoad::Unread
        };
        true
    }

    /// Retire a previous read or write, including a write for the same identifier.
    pub fn replace(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.load = SelectionLoad::Settled;
        self.revision
    }

    /// Only the most recent write may report an error.
    #[must_use]
    pub fn current(&self, revision: u64) -> bool {
        self.revision == revision
    }
}

/// Identity used for preferences can stay stable while classification changes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CockpitSelection {
    identity: Option<String>,
    lookup: VehicleKind,
    presentation: VehicleKind,
}

impl CockpitSelection {
    /// Check a pending preference read before presenting its result.
    #[must_use]
    pub fn matches(&self, identity: &str, kind: VehicleKind) -> bool {
        self.identity.as_deref() == Some(identity) && self.lookup == kind
    }

    /// Return (identity changed, any change). A preference save keeps the current presentation.
    pub fn select(
        &mut self,
        identity: String,
        lookup: VehicleKind,
        presentation: Option<VehicleKind>,
    ) -> (bool, bool) {
        let identity_changed = self.identity.as_ref() != Some(&identity);
        let changed = identity_changed
            || lookup != self.lookup
            || presentation.is_some_and(|p| p != self.presentation);
        if changed {
            self.identity = Some(identity);
            self.lookup = lookup;
            if let Some(p) = presentation {
                self.presentation = p;
            }
        }
        (identity_changed, changed)
    }
}

/// Limit repeated persistence work while forwarding new telemetry immediately.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GarageObservationGate {
    last: Option<GarageReading>,
    at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GarageReading {
    identity: String,
    battery: Option<u8>,
    voltage: Option<u32>,
}

impl GarageObservationGate {
    /// Flush once, even when the last reading just arrived. The next link
    /// always admits its first reading, including a reconnect to the same board.
    pub fn disconnect(&mut self) -> bool {
        self.last.take().is_some()
    }

    /// A restarted monotonic clock also starts a new interval.
    pub fn admit(
        &mut self,
        identity: String,
        battery: Option<u8>,
        voltage: Option<u32>,
        connected: bool,
        now_ms: u64,
    ) -> bool {
        if !connected {
            return self.disconnect();
        }
        let reading = GarageReading {
            identity,
            battery,
            voltage,
        };
        if self.last.as_ref() == Some(&reading)
            && now_ms.checked_sub(self.at_ms).is_some_and(|age| age < 1000)
        {
            return false;
        }
        self.last = Some(reading);
        self.at_ms = now_ms;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_read_cannot_replace_a_manual_selection_or_a_newer_read() {
        let mut load = SavedSelection::default();
        let first = load.begin().unwrap();
        assert_eq!(load.begin(), None);
        assert!(load.complete(first, false));
        let second = load.begin().unwrap();
        assert!(!load.complete(first, true));
        let write = load.replace();
        assert!(!load.complete(second, true));
        assert!(load.current(write));
        assert_eq!(load.begin(), None);
    }

    #[test]
    fn garage_flush_is_independent_of_the_observation_interval() {
        let mut gate = GarageObservationGate::default();
        assert!(!gate.disconnect());
        assert!(gate.admit("a".into(), Some(0), None, true, 100));
        assert!(!gate.admit("a".into(), Some(0), None, true, 101));
        assert!(gate.disconnect());
        assert!(!gate.disconnect());
        assert!(gate.admit("a".into(), Some(0), None, true, 102));
        assert!(gate.admit("b".into(), Some(0), None, true, 103));
        assert!(gate.admit("b".into(), Some(1), None, true, 104));
    }

    #[test]
    fn cockpit_and_garage_changes_are_detected_without_a_view() {
        let mut cockpit = CockpitSelection::default();
        let board = VehicleKind::Onewheel;
        assert_eq!(cockpit.select("a".into(), board, Some(board)), (true, true));
        assert_eq!(cockpit.select("a".into(), board, None), (false, false));
        assert_eq!(cockpit.select("b".into(), board, None), (true, true));
        assert!(!cockpit.matches("a", board));
        let mut garage = GarageObservationGate::default();
        let mut admit = |id: &str, ms, v| garage.admit(id.to_owned(), None, Some(v), true, ms);
        assert!(admit("a", 10, 62400));
        assert!(!admit("a", 1009, 62400));
        assert!(admit("a", 1010, 62400));
        assert!(admit("a", 1011, 62300));
        assert!(admit("b", 1012, 62300));
    }
}
