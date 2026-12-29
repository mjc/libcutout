//! The Watch receives opaque revisions so a dropped frame cannot lose a change.
//! Only the Watch knows when `WidgetKit` was actually asked to refresh.

use super::MobileWatchDeliveryHandle;

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileWatchFrameStateDto {
    Idle,
    Connecting,
    Disconnected,
    Live,
    Charging,
    Delayed,
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileWatchLifecycleDto {
    pub state: MobileWatchFrameStateDto,
    pub recording: bool,
    pub operating_state: Option<String>,
}

/// Exactly the readings and units used by the complication family. Wall clocks,
/// warning notices and transit metadata must never consume a refresh.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobileWatchObservationDto {
    pub lifecycle: MobileWatchLifecycleDto,
    pub ride_mode: String,
    pub unit: String,
    pub speed: Option<f64>,
    pub battery: Option<u8>,
    pub voltage: Option<String>,
    pub current: Option<String>,
    pub power: Option<String>,
    pub watts: Option<f64>,
    pub margin: Option<f64>,
    pub duration: Option<String>,
    pub distance: Option<String>,
}

impl MobileWatchObservationDto {
    fn has_reading(&self) -> bool {
        self.speed.is_some()
            || self.battery.is_some()
            || self.margin.is_some()
            || self.voltage.is_some()
            || self.current.is_some()
            || self.watts.is_some()
            || self.power.is_some()
            || self.duration.is_some()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileWatchComplicationPlanDto {
    pub lifecycle_id: String,
    pub observation_id: String,
    pub publish_readings: bool,
    pub reload_interval_seconds: u32,
    pub write_interval_seconds: u32,
}

#[derive(Debug, Default)]
pub(super) struct WatchComplications {
    last: Option<MobileWatchObservationDto>,
    lifecycle_id: String,
    observation_id: String,
}

impl WatchComplications {
    fn project(&mut self, next: MobileWatchObservationDto) -> MobileWatchComplicationPlanDto {
        if self
            .last
            .as_ref()
            .is_none_or(|last| last.lifecycle != next.lifecycle)
        {
            self.lifecycle_id = uuid::Uuid::new_v4().to_string();
        }
        if self.last.as_ref() != Some(&next) {
            self.observation_id = uuid::Uuid::new_v4().to_string();
        }
        let publish_readings = match next.lifecycle.state {
            MobileWatchFrameStateDto::Live | MobileWatchFrameStateDto::Charging => {
                next.has_reading()
            }
            _ => false,
        };
        self.last = Some(next);
        MobileWatchComplicationPlanDto {
            lifecycle_id: self.lifecycle_id.clone(),
            observation_id: self.observation_id.clone(),
            publish_readings,
            reload_interval_seconds: 15 * 60,
            write_interval_seconds: 1,
        }
    }
}

#[uniffi::export]
impl MobileWatchDeliveryHandle {
    /// Apply the same policy to direct replies, reachable messages and application context.
    #[must_use]
    pub fn complication_plan(
        &self,
        observation: MobileWatchObservationDto,
    ) -> MobileWatchComplicationPlanDto {
        self.lock().complications.project(observation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn live() -> MobileWatchObservationDto {
        MobileWatchObservationDto {
            lifecycle: MobileWatchLifecycleDto {
                state: MobileWatchFrameStateDto::Live,
                recording: false,
                operating_state: None,
            },
            ride_mode: "drive".to_owned(),
            unit: "mph".to_owned(),
            speed: None,
            battery: None,
            voltage: None,
            current: None,
            power: None,
            watts: None,
            margin: None,
            duration: None,
            distance: None,
        }
    }

    #[test]
    fn repeated_reads_and_missed_deliveries_keep_the_current_revision() {
        let policy = MobileWatchDeliveryHandle::new();
        let mut next = live();
        let first = policy.complication_plan(next.clone());
        assert!(!first.publish_readings);
        assert_eq!(first.reload_interval_seconds, 900);
        assert_eq!(policy.complication_plan(next.clone()), first);
        next.speed = Some(0.0);
        let stopped = policy.complication_plan(next.clone());
        assert!(stopped.publish_readings);
        assert_eq!(first.lifecycle_id, stopped.lifecycle_id);
        assert_ne!(first.observation_id, stopped.observation_id);
        assert_eq!(policy.complication_plan(next.clone()), stopped);
        next.lifecycle.recording = true;
        let started = policy.complication_plan(next.clone());
        assert_ne!(started.lifecycle_id, stopped.lifecycle_id);
        next.lifecycle.state = MobileWatchFrameStateDto::Disconnected;
        let lost = policy.complication_plan(next);
        assert!(!lost.publish_readings);
        assert_ne!(lost.lifecycle_id, started.lifecycle_id);
    }

    #[test]
    fn a_single_fresh_field_is_enough_but_a_unit_or_parked_flag_is_not() {
        let mut frame = live();
        frame.lifecycle.operating_state = Some("parked".into());
        assert!(!frame.has_reading());
        frame.current = Some("0 A".into());
        assert!(frame.has_reading());
        frame.current = None;
        frame.duration = Some("0:00".into());
        assert!(frame.has_reading());
    }
}
