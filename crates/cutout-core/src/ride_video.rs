//! Frame timing for a short, silent recap of a saved ride.

/// A 15 fps clip, capped at 30 seconds. Each sample is computed from its
/// absolute frame number so fractional milliseconds never accumulate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RideVideoRecap {
    duration_us: u64,
    frame_count: u32,
}

impl RideVideoRecap {
    const FPS: u32 = 15;
    const MAX_FRAMES: u32 = 30 * Self::FPS;

    /// Reject empty rides and durations outside the microsecond time base.
    #[must_use]
    pub fn new(duration_ms: u64) -> Option<Self> {
        let microseconds = duration_ms.checked_mul(1_000)?;
        let count = (u128::from(duration_ms) * u128::from(Self::FPS)).div_ceil(1_000);
        let frame_count = u32::try_from(count.min(u128::from(Self::MAX_FRAMES))).ok()?;
        (frame_count > 0).then_some(Self {
            duration_us: microseconds,
            frame_count,
        })
    }

    /// Number of frames to encode at 15 fps.
    #[must_use]
    pub const fn frame_count(self) -> u32 {
        self.frame_count
    }

    /// Ride-relative sample time, independent of the encoder's output timestamp.
    #[must_use]
    pub fn frame_time_us(self, frame_index: u32) -> Option<u64> {
        if frame_index >= self.frame_count {
            return None;
        }
        let index = u128::from(frame_index);
        let real_time = index * 1_000_000 / u128::from(Self::FPS);
        let compressed = index * u128::from(self.duration_us) / u128::from(Self::MAX_FRAMES);
        u64::try_from(real_time.max(compressed)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recap_uses_real_time_for_short_rides_and_bounds_the_last_partial_frame() {
        let short = RideVideoRecap::new(1_040).unwrap();
        assert_eq!(short.frame_count(), 16);
        assert_eq!(short.frame_time_us(0), Some(0));
        assert_eq!(short.frame_time_us(1), Some(66_666));
        assert_eq!(short.frame_time_us(15), Some(1_000_000));
        assert_eq!(short.frame_time_us(16), None);
        assert_eq!(RideVideoRecap::new(1).unwrap().frame_count(), 1);
        assert!(RideVideoRecap::new(0).is_none());
        assert!(RideVideoRecap::new(u64::MAX).is_none());
    }

    #[test]
    fn recap_compresses_long_rides_with_no_cumulative_rounding() {
        let long = RideVideoRecap::new(3_601_777).unwrap();
        assert_eq!(long.frame_count(), 450);
        assert_eq!(long.frame_time_us(225), Some(1_800_888_500));
        assert_eq!(long.frame_time_us(449), Some(3_601_777_000 * 449 / 450));
        assert_eq!(long.frame_time_us(450), None);
        assert_eq!(long.frame_time_us(u32::MAX), None);
        let largest = RideVideoRecap::new(u64::MAX / 1_000).unwrap();
        assert!(largest.frame_time_us(449).is_some());
    }
}
