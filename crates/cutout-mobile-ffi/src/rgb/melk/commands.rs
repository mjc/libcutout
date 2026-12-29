//! Typed mobile controls for the MELK accessory; no raw-payload API.

use crate::{MobileMelkLightingError, MobileMelkLightingWriteDto, MobileRgbLightingRecordError};
use cutout_core::{LightingPlayback, MelkClock, MelkControl, MelkSchedule};
use cutout_protocols::MelkLightingProfile;

/// Controller-local playback. Music uses the accessory microphone, not the phone.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileLightingPlaybackDto {
    /// Solid RGB.
    Solid,
    /// Reference pattern ID and native speed.
    Effect {
        /// Bounded MELK-OC21 pattern ID (0..=227).
        pattern: u8,
        /// Native speed (0..=255).
        speed: u8,
    },
    /// Accessory microphone effect and gain.
    Music {
        /// Microphone effect index (0..=7).
        effect: u8,
        /// Gain (0..=100 percent).
        sensitivity: u8,
    },
}

impl TryFrom<MobileLightingPlaybackDto> for LightingPlayback {
    type Error = MobileRgbLightingRecordError;
    fn try_from(value: MobileLightingPlaybackDto) -> Result<Self, Self::Error> {
        Ok(match value {
            MobileLightingPlaybackDto::Solid => Self::Solid,
            MobileLightingPlaybackDto::Effect { pattern, speed } => {
                let pattern: cutout_core::MelkPattern =
                    pattern.try_into().map_err(|_| Self::Error::InvalidState)?;
                Self::Effect { pattern, speed }
            }
            MobileLightingPlaybackDto::Music {
                effect,
                sensitivity,
            } => {
                let effect: cutout_core::MelkMusicEffect =
                    effect.try_into().map_err(|_| Self::Error::InvalidState)?;
                let sensitivity: cutout_core::MelkSensitivity = sensitivity
                    .try_into()
                    .map_err(|_| Self::Error::InvalidState)?;
                Self::Music {
                    effect,
                    sensitivity,
                }
            }
        })
    }
}

impl From<LightingPlayback> for MobileLightingPlaybackDto {
    fn from(value: LightingPlayback) -> Self {
        match value {
            LightingPlayback::Solid => Self::Solid,
            LightingPlayback::Effect { pattern, speed } => Self::Effect {
                pattern: pattern.value(),
                speed,
            },
            LightingPlayback::Music {
                effect,
                sensitivity,
            } => Self::Music {
                effect: effect.value(),
                sensitivity: sensitivity.value(),
            },
        }
    }
}

/// One on/off scheduler slot. Repeat mask: Monday=1 through Sunday=64; zero is one-shot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMelkScheduleDto {
    /// The on slot when true; the off slot otherwise.
    pub power_on: bool,
    /// Local hour (0..=23).
    pub hour: u8,
    /// Local minute (0..=59).
    pub minute: u8,
    /// Repeating weekday mask (0..=127).
    pub days: u8,
    /// Whether this slot is enabled.
    pub enabled: bool,
}

/// Current local clock time used before writing a schedule.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileMelkClockDto {
    /// Local hour (0..=23).
    pub hour: u8,
    /// Local minute (0..=59).
    pub minute: u8,
    /// Local second (0..=59).
    pub second: u8,
    /// ISO weekday: Monday=1, Sunday=7.
    pub weekday: u8,
}

fn power(on: bool) -> cutout_core::LightingPowerState {
    if on {
        cutout_core::LightingPowerState::On
    } else {
        cutout_core::LightingPowerState::Off
    }
}

pub(crate) fn plan_schedule(
    schedule: MobileMelkScheduleDto,
    clock: MobileMelkClockDto,
) -> Result<Vec<MobileMelkLightingWriteDto>, MobileMelkLightingError> {
    let schedule = MelkSchedule::new(
        power(schedule.power_on),
        schedule.hour,
        schedule.minute,
        schedule.days,
        schedule.enabled,
    )
    .map_err(|_| MobileMelkLightingError::InvalidSchedule)?;
    let clock = MelkClock::new(clock.hour, clock.minute, clock.second, clock.weekday)
        .map_err(|_| MobileMelkLightingError::InvalidClock)?;
    Ok([
        MelkLightingProfile::control_action(MelkControl::Clock(clock)),
        MelkLightingProfile::control_action(MelkControl::Schedule(schedule)),
    ]
    .into_iter()
    .map(crate::mobile_melk_transport_action)
    .collect())
}
