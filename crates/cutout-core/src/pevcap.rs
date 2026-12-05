use core::convert::Infallible;

use crate::CaptureSettingsObservation;
#[cfg(feature = "serde")]
use crate::{CaptureSettingsObservationError, MAX_CAPTURE_SETTINGS_OBSERVATIONS};

#[cfg(feature = "serde")]
use std::io::{self, BufRead, BufReader, Read};

use arrayvec::ArrayVec;
use bytes::Bytes;
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[cfg(any(feature = "serde", test))]
use crate::GattRoles;
#[cfg(feature = "serde")]
use crate::VerificationStatus;
#[cfg(any(feature = "serde", test))]
use crate::VescControllerId;
use crate::{
    DEFAULT_REPLAY_OUTPUT_LIMIT, DeviceEvent, GattChannel, GattFingerprint, HostSession, LinkInfo,
    MonotonicTimestamp, NotificationChunkLen, ProtocolFamily, ProtocolSession,
    RawTelemetryReadback, ReplayChunkComparison, RequestTarget, SemanticEventCount, SessionInput,
    SessionOutput, SessionOutputError, TransportWriteLimit, VerifiedValue, WallClockUnixTimestamp,
    WriteMode, drain_semantic_events_checked,
};

/// PEVCAP file format magic bytes.
pub const PEVCAP_MAGIC: [u8; 8] = *b"PEVCAP\0\0";

/// Current major PEVCAP format version.
pub const PEVCAP_VERSION_MAJOR: u16 = 1;

/// Current minor PEVCAP format version.
pub const PEVCAP_VERSION_MINOR: u16 = 5;

/// Maximum captured advertisement service UUIDs stored in the PEVCAP header.
pub const PEVCAP_MAX_ADVERTISED_SERVICES: usize = 8;

/// Maximum GATT fingerprints stored in the PEVCAP header.
pub const PEVCAP_MAX_GATT_FINGERPRINTS: usize = 16;

/// Maximum header annotations, including capture metadata and action boundaries.
pub const PEVCAP_MAX_ANNOTATIONS: usize = 256;

/// Maximum entries in each resolver evidence or warning list.
pub const PEVCAP_MAX_RESOLVER_CONTEXT: usize = 8;

/// Stable annotation key used for labeled capture sessions.
pub const PEVCAP_CAPTURE_LABEL_ANNOTATION_KEY: &str = "capture_label";

/// Stable annotation key used for capture privacy class.
pub const PEVCAP_CAPTURE_PRIVACY_ANNOTATION_KEY: &str = "capture_privacy";

/// Stable annotation key used for capture redistribution permission.
pub const PEVCAP_CAPTURE_DISTRIBUTION_ANNOTATION_KEY: &str = "capture_distribution";

/// Stable annotation key used for capture-level evidence class.
pub const PEVCAP_CAPTURE_EVIDENCE_ANNOTATION_KEY: &str = "capture_evidence";

#[cfg(feature = "serde")]
const PEVCAP_BINARY_LENGTH_PREFIX_BYTES: usize = 4;

#[cfg(feature = "serde")]
const PEVCAP_MAX_STREAM_PAYLOAD_BYTES: usize = 1024 * 1024;

#[cfg(feature = "serde")]
const PEVCAP_MAX_JSONL_LINE_BYTES: usize = 1024 * 1024;

/// Standard hardware capture session labels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureSessionLabel {
    /// Device powered on and stationary.
    PoweredOnStationary,

    /// Device rolling forward.
    RollingForward,

    /// Device rolling backward.
    RollingBackward,

    /// Wheel lifted safely off the ground.
    LiftedWheel,

    /// Device connected to a charger.
    Charging,

    /// Headlight toggled during capture.
    HeadlightToggled,

    /// Horn or alert sound triggered during capture.
    Horn,

    /// Ride mode changed during capture.
    RideModeChange,

    /// Alarm threshold changed during capture.
    AlarmChange,

    /// BMS screen or app BMS view observed during capture.
    BmsScreen,

    /// Disconnect and reconnect path observed.
    DisconnectReconnect,

    /// Device power-cycled around the capture.
    PowerCycle,
    /// Riding interval.
    Ride,
    /// Balancing interval.
    Balancing,
    /// Low beam observed on.
    LowBeamOn,
    /// Low beam observed off.
    LowBeamOff,
    /// High beam observed on.
    HighBeamOn,
    /// High beam observed off.
    HighBeamOff,
    /// Hard pedal response observed.
    PedalsHard,
    /// Medium pedal response observed.
    PedalsMedium,
    /// Soft pedal response observed.
    PedalsSoft,
    /// Trip reset observed.
    ResetTrip,
    /// Software lock observed.
    SoftwareLock,
    /// Software unlock observed.
    SoftwareUnlock,
    /// Tiltback speed observation.
    TiltbackSpeed,
    /// Speed alarm observation.
    AlarmSpeed,
    /// Pedal angle adjustment observation.
    AngleAdjustment,
    /// Ride mode observation.
    RideMode,
    /// PWM observation.
    PwmPercent,
    /// Numeric pedal hardness changed.
    PedalHardness,
    /// Wheel display brightness changed.
    DisplayBrightness,
    /// Dynamic assist changed.
    DynamicAssist,
    /// Pedal-dip compensation changed.
    PedalDipCompensation,
    /// Lateral cutoff changed.
    LateralCutoff,
    /// Voltage correction changed.
    VoltageCorrection,
    /// Wheel display units changed.
    DisplayUnits,
    /// Brake overpressure alarm changed.
    BrakeOverpressureAlarm,
    /// Beeper volume changed.
    BeeperVolume,
    /// Roll-angle mode changed.
    RollAngleMode,
    /// LED pattern changed.
    LedPattern,
}

impl CaptureSessionLabel {
    /// All standard capture labels in stable taxonomy order.
    pub const ALL: [Self; 40] = [
        Self::PoweredOnStationary,
        Self::RollingForward,
        Self::RollingBackward,
        Self::LiftedWheel,
        Self::Charging,
        Self::HeadlightToggled,
        Self::Horn,
        Self::RideModeChange,
        Self::AlarmChange,
        Self::BmsScreen,
        Self::DisconnectReconnect,
        Self::PowerCycle,
        Self::Ride,
        Self::Balancing,
        Self::LowBeamOn,
        Self::LowBeamOff,
        Self::HighBeamOn,
        Self::HighBeamOff,
        Self::PedalsHard,
        Self::PedalsMedium,
        Self::PedalsSoft,
        Self::ResetTrip,
        Self::SoftwareLock,
        Self::SoftwareUnlock,
        Self::TiltbackSpeed,
        Self::AlarmSpeed,
        Self::AngleAdjustment,
        Self::RideMode,
        Self::PwmPercent,
        Self::PedalHardness,
        Self::DisplayBrightness,
        Self::DynamicAssist,
        Self::PedalDipCompensation,
        Self::LateralCutoff,
        Self::VoltageCorrection,
        Self::DisplayUnits,
        Self::BrakeOverpressureAlarm,
        Self::BeeperVolume,
        Self::RollAngleMode,
        Self::LedPattern,
    ];

    /// Stable lowercase slug used in PEVCAP annotations and Beads issue notes.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::PoweredOnStationary => "powered_on_stationary",
            Self::RollingForward => "rolling_forward",
            Self::RollingBackward => "rolling_backward",
            Self::LiftedWheel => "lifted_wheel",
            Self::Charging => "charging",
            Self::HeadlightToggled => "headlight_toggled",
            Self::Horn => "horn",
            Self::RideModeChange => "ride_mode_change",
            Self::AlarmChange => "alarm_change",
            Self::BmsScreen => "bms_screen",
            Self::DisconnectReconnect => "disconnect_reconnect",
            Self::PowerCycle => "power_cycle",
            Self::Ride => "ride",
            Self::Balancing => "balancing",
            Self::LowBeamOn => "low_beam_on",
            Self::LowBeamOff => "low_beam_off",
            Self::HighBeamOn => "high_beam_on",
            Self::HighBeamOff => "high_beam_off",
            Self::PedalsHard => "pedals_hard",
            Self::PedalsMedium => "pedals_medium",
            Self::PedalsSoft => "pedals_soft",
            Self::ResetTrip => "reset_trip",
            Self::SoftwareLock => "software_lock",
            Self::SoftwareUnlock => "software_unlock",
            Self::TiltbackSpeed => "tiltback_speed",
            Self::AlarmSpeed => "alarm_speed",
            Self::AngleAdjustment => "angle_adjustment",
            Self::RideMode => "ride_mode",
            Self::PwmPercent => "pwm_percent",
            Self::PedalHardness => "pedal_hardness",
            Self::DisplayBrightness => "display_brightness",
            Self::DynamicAssist => "dynamic_assist",
            Self::PedalDipCompensation => "pedal_dip_compensation",
            Self::LateralCutoff => "lateral_cutoff",
            Self::VoltageCorrection => "voltage_correction",
            Self::DisplayUnits => "display_units",
            Self::BrakeOverpressureAlarm => "brake_overpressure_alarm",
            Self::BeeperVolume => "beeper_volume",
            Self::RollAngleMode => "roll_angle_mode",
            Self::LedPattern => "led_pattern",
        }
    }

    /// Stable PEVCAP annotation string for this label.
    #[must_use]
    pub fn annotation(self) -> String {
        format!("{}={}", PEVCAP_CAPTURE_LABEL_ANNOTATION_KEY, self.slug())
    }
}

#[cfg(test)]
mod capture_label_transition_tests {
    use super::*;

    #[test]
    fn capture_label_exclusivity_is_irreflexive_and_symmetric() {
        for left in CaptureSessionLabel::ALL {
            assert!(!left.is_mutually_exclusive(left), "{}", left.slug());
            for right in CaptureSessionLabel::ALL {
                assert_eq!(
                    left.is_mutually_exclusive(right),
                    right.is_mutually_exclusive(left)
                );
            }
        }
    }

    #[test]
    fn capture_label_closure_is_ordered_and_idempotent() {
        let mut labels = CaptureLabelState::default();
        labels.start(CaptureSessionLabel::Ride).for_each(drop);
        labels.start(CaptureSessionLabel::Balancing).for_each(drop);
        assert_eq!(
            labels.close().collect::<Vec<_>>(),
            [
                CaptureLabelTransition::Stopped(CaptureSessionLabel::Ride),
                CaptureLabelTransition::Stopped(CaptureSessionLabel::Balancing),
            ]
        );
        assert_eq!(labels.close().count(), 0);
        assert_eq!(labels.active().len(), 0);
        for label in CaptureSessionLabel::ALL {
            for boundary in [
                CaptureLabelTransition::Started(label),
                CaptureLabelTransition::Stopped(label),
            ] {
                assert_eq!(
                    CaptureLabelTransition::from_annotation_value(&boundary.annotation_value()),
                    Some(boundary)
                );
            }
        }
        assert_eq!(
            CaptureLabelTransition::from_annotation_value("custom_start"),
            None
        );
    }

    #[test]
    fn exclusive_capture_labels_stop_before_starting_the_replacement() {
        let mut labels = CaptureLabelState::default();
        assert_eq!(labels.start(CaptureSessionLabel::LowBeamOn).count(), 1);
        let changes: Vec<_> = labels.start(CaptureSessionLabel::LowBeamOff).collect();
        assert_eq!(
            changes,
            [
                CaptureLabelTransition::Stopped(CaptureSessionLabel::LowBeamOn),
                CaptureLabelTransition::Started(CaptureSessionLabel::LowBeamOff),
            ]
        );
        assert_eq!(labels.active(), &[CaptureSessionLabel::LowBeamOff]);
        assert_eq!(labels.start(CaptureSessionLabel::LowBeamOff).count(), 0);
        assert_eq!(labels.stop(CaptureSessionLabel::LowBeamOn), None);
    }
}

/// One ordered boundary of a labeled capture interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureLabelTransition {
    /// The interval started.
    Started(CaptureSessionLabel),
    /// The interval stopped.
    Stopped(CaptureSessionLabel),
}

impl CaptureLabelTransition {
    /// Parses an interval boundary using the existing capture-label vocabulary.
    #[must_use]
    pub fn from_annotation_value(value: &str) -> Option<Self> {
        let (slug, starts) = if let Some(slug) = value.strip_suffix("_start") {
            (slug, true)
        } else {
            (value.strip_suffix("_stop")?, false)
        };
        let label = CaptureSessionLabel::ALL
            .into_iter()
            .find(|label| label.slug() == slug)?;
        Some(if starts {
            Self::Started(label)
        } else {
            Self::Stopped(label)
        })
    }

    /// Stable value of the existing `capture_label` annotation.
    #[must_use]
    pub fn annotation_value(self) -> String {
        match self {
            Self::Started(label) => format!("{}_start", label.slug()),
            Self::Stopped(label) => format!("{}_stop", label.slug()),
        }
    }
}

/// Active annotation intervals. Duplicate actions are no-ops and mutually
/// exclusive observations always end the old interval before starting the new one.
#[derive(Clone, Debug, Default)]
pub struct CaptureLabelState {
    active: Vec<CaptureSessionLabel>,
}

impl CaptureLabelState {
    /// Reconstructs open intervals from the ordered capture header evidence.
    #[must_use]
    pub fn from_annotations<'a>(annotations: impl IntoIterator<Item = &'a str>) -> Self {
        let mut labels = Self::default();
        for annotation in annotations {
            let Some((PEVCAP_CAPTURE_LABEL_ANNOTATION_KEY, value)) = annotation.split_once('=')
            else {
                continue;
            };
            match CaptureLabelTransition::from_annotation_value(value) {
                Some(CaptureLabelTransition::Started(label)) => labels.start(label).for_each(drop),
                Some(CaptureLabelTransition::Stopped(label)) => {
                    labels.stop(label);
                }
                None => {}
            }
        }
        labels
    }

    /// Current labels in their start order; bounded by the finite label vocabulary.
    #[must_use]
    pub fn active(&self) -> &[CaptureSessionLabel] {
        &self.active
    }

    /// Starts an interval and returns at most two ordered annotation boundaries.
    pub fn start(
        &mut self,
        label: CaptureSessionLabel,
    ) -> impl Iterator<Item = CaptureLabelTransition> + use<> {
        let changes = if self.active.contains(&label) {
            [None, None]
        } else {
            let previous = self
                .active
                .iter()
                .copied()
                .find(|&active| label.is_mutually_exclusive(active));
            let stopped = previous.and_then(|previous| self.stop(previous));
            self.active.push(label);
            [stopped, Some(CaptureLabelTransition::Started(label))]
        };
        changes.into_iter().flatten()
    }

    /// Stops an active interval; repeated stops do not emit evidence.
    pub fn stop(&mut self, label: CaptureSessionLabel) -> Option<CaptureLabelTransition> {
        let index = self.active.iter().position(|&active| active == label)?;
        self.active.remove(index);
        Some(CaptureLabelTransition::Stopped(label))
    }

    /// Closes every active interval in start order; repeated closure emits nothing.
    pub fn close(&mut self) -> impl Iterator<Item = CaptureLabelTransition> + use<> {
        std::mem::take(&mut self.active)
            .into_iter()
            .map(CaptureLabelTransition::Stopped)
    }
}

impl CaptureSessionLabel {
    /// Whether two labels describe incompatible observations of the same feature.
    #[must_use]
    pub fn is_mutually_exclusive(self, other: Self) -> bool {
        match self {
            Self::LowBeamOn => other == Self::LowBeamOff,
            Self::LowBeamOff => other == Self::LowBeamOn,
            Self::HighBeamOn => other == Self::HighBeamOff,
            Self::HighBeamOff => other == Self::HighBeamOn,
            Self::PedalsHard => [Self::PedalsMedium, Self::PedalsSoft].contains(&other),
            Self::PedalsMedium => [Self::PedalsHard, Self::PedalsSoft].contains(&other),
            Self::PedalsSoft => [Self::PedalsHard, Self::PedalsMedium].contains(&other),
            Self::SoftwareLock => other == Self::SoftwareUnlock,
            Self::SoftwareUnlock => other == Self::SoftwareLock,
            _ => false,
        }
    }
}

/// Capture privacy state for long-lived PEVCAP files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapturePrivacy {
    /// Capture contains private identifiers, timing, location-adjacent data, or
    /// user annotations and should not be redistributed.
    Private,

    /// Sensitive data has been intentionally redacted.
    Redacted,
}

impl CapturePrivacy {
    /// Stable lowercase slug used in PEVCAP annotations and Beads issue notes.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Redacted => "redacted",
        }
    }

    /// Stable PEVCAP annotation string for this privacy marker.
    #[must_use]
    pub fn annotation(self) -> String {
        format!("{}={}", PEVCAP_CAPTURE_PRIVACY_ANNOTATION_KEY, self.slug())
    }
}

/// Capture redistribution permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureDistribution {
    /// Capture can be redistributed as a checked-in fixture or shared corpus
    /// item.
    Redistributable,
}

impl CaptureDistribution {
    /// Stable lowercase slug used in PEVCAP annotations and Beads issue notes.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Redistributable => "redistributable",
        }
    }

    /// Stable PEVCAP annotation string for this redistribution marker.
    #[must_use]
    pub fn annotation(self) -> String {
        format!(
            "{}={}",
            PEVCAP_CAPTURE_DISTRIBUTION_ANNOTATION_KEY,
            self.slug()
        )
    }
}

/// Capture-level evidence class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureEvidence {
    /// Evidence was recorded from actual Bluetooth hardware.
    HardwareTested,

    /// Evidence is inferred from indirect source, model, or fixture data.
    Inferred,

    /// Evidence has not been verified.
    Unverified,
}

impl CaptureEvidence {
    /// Stable lowercase slug used in PEVCAP annotations and Beads issue notes.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::HardwareTested => "hardware_tested",
            Self::Inferred => "inferred",
            Self::Unverified => "unverified",
        }
    }

    /// Stable PEVCAP annotation string for this evidence marker.
    #[must_use]
    pub fn annotation(self) -> String {
        format!("{}={}", PEVCAP_CAPTURE_EVIDENCE_ANNOTATION_KEY, self.slug())
    }
}

/// Current PEVCAP format version.
#[cfg_attr(feature = "serde", derive(Deserialize, Serialize))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PevcapFormatVersion {
    /// Major version number.
    pub major: u16,

    /// Minor version number.
    pub minor: u16,
}

impl PevcapFormatVersion {
    /// Returns the format version currently produced by Cutout.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            major: PEVCAP_VERSION_MAJOR,
            minor: PEVCAP_VERSION_MINOR,
        }
    }

    /// Returns whether this is the current capture format.
    #[must_use]
    pub const fn is_supported(self) -> bool {
        self.major == PEVCAP_VERSION_MAJOR && self.minor == PEVCAP_VERSION_MINOR
    }
}

/// Supported PEVCAP byte encodings for file and tooling surfaces.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PevcapEncoding {
    /// Line-delimited JSON representation for review.
    Jsonl,

    /// Binary PEVCAP container representation for storage and replay tooling.
    Binary,
}

/// Streaming PEVCAP reader that owns only the current record.
#[cfg(feature = "serde")]
#[derive(Debug)]
pub struct PevcapReader<R: Read> {
    state: PevcapReaderState<R>,
}

/// One event from a streaming PEVCAP capture.
///
/// JSONL preserves the physical interleaving of transport, location, and settings lines.
/// The binary container stores each event kind in a separate section.
#[allow(
    clippy::large_enum_variant,
    reason = "stream events own decoded records without another heap allocation"
)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PevcapEvent {
    /// A BLE transport record.
    Record(PevcapRecord),

    /// Independently entered settings values with their original provenance.
    SettingsObservation(CaptureSettingsObservation),

    /// An independent Core Location observation.
    Location(PevcapLocationSample),

    /// A location observation that decoded structurally but failed canonical validation.
    ///
    /// The raw observation remains attached so callers can retain it as evidence while excluding
    /// it from route admission.
    LocationRejected(PevcapLocationRejection),
}

#[cfg(feature = "serde")]
#[derive(Debug)]
enum PevcapReaderState<R: Read> {
    Jsonl {
        reader: BufReader<R>,
        line_number: usize,
        header: PevcapHeader,
        line: String,
        settings_observation_count: usize,
    },
    Binary {
        reader: R,
        remaining_records: u32,
        remaining_locations: u32,
        locations_count_read: bool,
        remaining_settings: u32,
        settings_count_read: bool,
        header: PevcapHeader,
        finished: bool,
    },
}

/// Error returned while streaming a PEVCAP file.
#[cfg(feature = "serde")]
#[derive(Debug, Error)]
pub enum PevcapStreamError {
    /// JSONL stream failure.
    #[error(transparent)]
    Jsonl(#[from] PevcapJsonlError),

    /// Binary stream failure.
    #[error(transparent)]
    Binary(#[from] PevcapBinaryError),
}

#[cfg(feature = "serde")]
impl<R: Read> PevcapReader<R> {
    /// Opens a streaming reader and validates its header before returning.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapStreamError`] when the header is malformed or cannot be
    /// read from the underlying stream.
    pub fn new(reader: R, encoding: PevcapEncoding) -> Result<Self, PevcapStreamError> {
        match encoding {
            PevcapEncoding::Jsonl => Self::new_jsonl(reader).map_err(Into::into),
            PevcapEncoding::Binary => Self::new_binary(reader).map_err(Into::into),
        }
    }

    fn new_jsonl(reader: R) -> Result<Self, PevcapJsonlError> {
        let mut reader = BufReader::new(reader);
        let mut line = String::new();
        let mut line_number = 0;

        loop {
            line.clear();
            if read_stream_jsonl_line(&mut reader, &mut line)? == 0 {
                return Err(PevcapJsonlError::MissingHeader);
            }
            line_number += 1;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parsed = serde_json::from_str::<PevcapJsonlLine>(trimmed).map_err(|source| {
                PevcapJsonlError::Deserialize {
                    line: line_number,
                    source,
                }
            })?;
            let PevcapJsonlLine::Header {
                magic,
                version,
                header,
            } = parsed
            else {
                return Err(PevcapJsonlError::MissingHeader);
            };
            if magic != PEVCAP_MAGIC {
                return Err(PevcapJsonlError::InvalidMagic { line: line_number });
            }
            if !version.is_supported() {
                return Err(PevcapJsonlError::UnsupportedVersion {
                    line: line_number,
                    version,
                });
            }
            return Ok(Self {
                state: PevcapReaderState::Jsonl {
                    reader,
                    line_number,
                    header: header.try_into_header()?,
                    line: String::new(),
                    settings_observation_count: 0,
                },
            });
        }
    }

    fn new_binary(mut reader: R) -> Result<Self, PevcapBinaryError> {
        let magic = read_stream_exact(&mut reader, PEVCAP_MAGIC.len(), PevcapBinarySection::Magic)?;
        if magic != PEVCAP_MAGIC {
            return Err(PevcapBinaryError::InvalidMagic);
        }
        let version = PevcapFormatVersion {
            major: read_stream_u16(&mut reader, PevcapBinarySection::Version)?,
            minor: read_stream_u16(&mut reader, PevcapBinarySection::Version)?,
        };
        if !version.is_supported() {
            return Err(PevcapBinaryError::UnsupportedVersion { version });
        }
        let header = read_stream_len_prefixed(&mut reader, PevcapBinarySection::Header)?;
        let header = serde_json::from_slice::<PevcapHeaderJson>(&header)
            .map_err(|source| PevcapBinaryError::Deserialize {
                section: PevcapBinarySection::Header,
                source,
            })?
            .try_into_header()?;
        let remaining_records = read_stream_u32(&mut reader, PevcapBinarySection::RecordCount)?;
        Ok(Self {
            state: PevcapReaderState::Binary {
                reader,
                remaining_records,
                remaining_locations: 0,
                locations_count_read: false,
                remaining_settings: 0,
                settings_count_read: false,
                header,
                finished: false,
            },
        })
    }

    /// Returns the validated capture header.
    #[must_use]
    pub fn header(&self) -> &PevcapHeader {
        match &self.state {
            PevcapReaderState::Jsonl { header, .. } | PevcapReaderState::Binary { header, .. } => {
                header
            }
        }
    }

    /// Reads the next transport record, validating and skipping other event kinds.
    ///
    /// # Errors
    /// Returns a stream error for malformed evidence or an underlying read failure.
    pub fn next_record(&mut self) -> Result<Option<PevcapRecord>, PevcapStreamError> {
        while let Some(event) = self.next_event()? {
            if let PevcapEvent::Record(record) = event {
                return Ok(Some(record));
            }
        }
        Ok(None)
    }

    /// Reads the next event in the capture's streaming order.
    ///
    /// Use this method when transport and location timing must be replayed together. Do not mix
    /// it with [`Self::next_record`] or [`Self::next_location`] on the same reader.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapStreamError`] when the next event is malformed, the stream is truncated,
    /// or an underlying read fails.
    pub fn next_event(&mut self) -> Result<Option<PevcapEvent>, PevcapStreamError> {
        if let PevcapReaderState::Binary { .. } = &self.state {
            return self.next_binary_event();
        }
        let PevcapReaderState::Jsonl {
            reader,
            line_number,
            line,
            settings_observation_count,
            ..
        } = &mut self.state
        else {
            return Ok(None);
        };
        Self::next_jsonl_event(reader, line_number, line, settings_observation_count)
    }

    fn next_binary_event(&mut self) -> Result<Option<PevcapEvent>, PevcapStreamError> {
        let PevcapReaderState::Binary {
            reader,
            remaining_records,
            remaining_locations,
            locations_count_read,
            remaining_settings,
            settings_count_read,
            finished,
            ..
        } = &mut self.state
        else {
            return Ok(None);
        };
        if *remaining_records > 0 {
            let payload = read_stream_len_prefixed(reader, PevcapBinarySection::Record)?;
            *remaining_records -= 1;
            let record =
                serde_json::from_slice::<PevcapRecordJson>(&payload).map_err(|source| {
                    PevcapBinaryError::Deserialize {
                        section: PevcapBinarySection::Record,
                        source,
                    }
                })?;
            return Ok(Some(PevcapEvent::Record(
                record
                    .try_into_record()
                    .map_err(PevcapBinaryError::Record)?,
            )));
        }
        if !*locations_count_read {
            *remaining_locations = read_stream_u32(reader, PevcapBinarySection::LocationCount)?;
            *locations_count_read = true;
        }
        if *remaining_locations > 0 {
            let payload = read_stream_len_prefixed(reader, PevcapBinarySection::Location)?;
            *remaining_locations -= 1;
            let location =
                serde_json::from_slice::<PevcapLocationJson>(&payload).map_err(|source| {
                    PevcapBinaryError::Deserialize {
                        section: PevcapBinarySection::Location,
                        source,
                    }
                })?;
            return Ok(Some(location_event(location)));
        }
        if !*settings_count_read {
            *remaining_settings =
                read_stream_u32(reader, PevcapBinarySection::SettingsObservationCount)?;
            ensure_binary_settings_observation_count(*remaining_settings)?;
            *settings_count_read = true;
        }
        if *remaining_settings > 0 {
            let payload =
                read_stream_len_prefixed(reader, PevcapBinarySection::SettingsObservation)?;
            *remaining_settings -= 1;
            let observation = serde_json::from_slice::<CaptureSettingsObservation>(&payload)
                .map_err(|source| PevcapBinaryError::Deserialize {
                    section: PevcapBinarySection::SettingsObservation,
                    source,
                })?;
            observation
                .validate()
                .map_err(PevcapBinaryError::SettingsObservation)?;
            return Ok(Some(PevcapEvent::SettingsObservation(observation)));
        }
        if *finished {
            return Ok(None);
        }
        *finished = true;
        let trailing_len = read_stream_trailing_len(reader)?;
        if trailing_len == 0 {
            Ok(None)
        } else {
            Err(PevcapBinaryError::TrailingBytes { len: trailing_len }.into())
        }
    }

    /// Reads the next valid independent location, validating and skipping other events.
    ///
    /// # Errors
    /// Returns a stream error for malformed evidence or an underlying read failure.
    pub fn next_location(&mut self) -> Result<Option<PevcapLocationSample>, PevcapStreamError> {
        while let Some(event) = self.next_event()? {
            let observation = match event {
                PevcapEvent::Location(location) => location,
                PevcapEvent::LocationRejected(rejection) => rejection.observation,
                _ => continue,
            };
            if let Ok(location) = PevcapLocationJson::from(&observation).try_into_location() {
                return Ok(Some(location));
            }
        }
        Ok(None)
    }

    fn next_jsonl_event(
        reader: &mut BufReader<R>,
        line_number: &mut usize,
        line: &mut String,
        settings_observation_count: &mut usize,
    ) -> Result<Option<PevcapEvent>, PevcapStreamError> {
        loop {
            line.clear();
            if read_stream_jsonl_line(reader, line)? == 0 {
                return Ok(None);
            }
            *line_number += 1;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parsed = serde_json::from_str::<PevcapJsonlLine>(trimmed).map_err(|source| {
                PevcapJsonlError::Deserialize {
                    line: *line_number,
                    source,
                }
            })?;
            return match parsed {
                PevcapJsonlLine::Header { .. } => {
                    Err(PevcapJsonlError::DuplicateHeader { line: *line_number }.into())
                }
                PevcapJsonlLine::Record { record } => Ok(Some(PevcapEvent::Record(
                    record
                        .try_into_record()
                        .map_err(|source| PevcapJsonlError::Record {
                            line: *line_number,
                            source,
                        })?,
                ))),
                PevcapJsonlLine::Location { location } => Ok(Some(location_event(location))),
                PevcapJsonlLine::SettingsObservation { observation } => {
                    ensure_settings_observation_count(settings_observation_count.saturating_add(1))
                        .map_err(PevcapJsonlError::SettingsObservation)?;
                    observation
                        .validate()
                        .map_err(PevcapJsonlError::SettingsObservation)?;
                    *settings_observation_count += 1;
                    Ok(Some(PevcapEvent::SettingsObservation(observation)))
                }
            };
        }
    }
}

#[cfg(feature = "serde")]
fn location_event(location: PevcapLocationJson) -> PevcapEvent {
    let observation = location.into_raw_observation();
    match observation.location.canonical() {
        Ok(_) => PevcapEvent::Location(observation),
        Err(reason) => PevcapEvent::LocationRejected(PevcapLocationRejection {
            observation,
            reason,
        }),
    }
}

#[cfg(feature = "serde")]
impl<R: Read> PevcapReader<R> {
    /// Replays records from the stream into a host session without retaining
    /// the capture in memory.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapStreamError`] when a record cannot be decoded.
    pub fn replay_into_host<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
    ) -> Result<PevcapReplayStats, PevcapStreamError>
    where
        S: ProtocolSession,
    {
        self.replay_into_host_inner(mode, host, outputs, None, |_, _| {})
    }

    /// Replays records using a preflight result that says whether the capture
    /// contains an explicit `LinkUp` record.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapStreamError`] when a record cannot be decoded.
    pub fn replay_into_host_with_known_link_up<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
        contains_link_up: bool,
    ) -> Result<PevcapReplayStats, PevcapStreamError>
    where
        S: ProtocolSession,
    {
        self.replay_into_host_inner(mode, host, outputs, Some(contains_link_up), |_, _| {})
    }

    /// Replays with caller-owned context around each original record.
    ///
    /// The callback receives Before and After once for every record, including
    /// outbound writes. Before follows any synthetic link-up and precedes explicit
    /// link handling or notification chunking; After follows the complete host input.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapStreamError`] when a record cannot be decoded.
    pub fn replay_into_host_with_record_context<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
        contains_link_up: bool,
        record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    ) -> Result<PevcapReplayStats, PevcapStreamError>
    where
        S: ProtocolSession,
    {
        self.replay_into_host_inner(mode, host, outputs, Some(contains_link_up), record_context)
    }

    fn replay_into_host_inner<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
        contains_link_up: Option<bool>,
        mut record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    ) -> Result<PevcapReplayStats, PevcapStreamError>
    where
        S: ProtocolSession,
    {
        let write_limit = self.header().write_limit;
        let mut stats = PevcapReplayStats::default();
        let mut saw_record = false;

        while let Some(record) = self.next_record()? {
            stats.max_notification_len =
                stats
                    .max_notification_len
                    .max(if record.direction == PevcapDirection::Inbound {
                        record.bytes.len()
                    } else {
                        0
                    });
            if !saw_record
                && record.direction != PevcapDirection::LinkUp
                && contains_link_up != Some(true)
            {
                host.ingest_link_up(LinkInfo {
                    monotonic_ms: MonotonicTimestamp::new(0),
                    max_write_len: write_limit,
                });
                host.drain_outputs_into(outputs);
                stats.replay_input_count += 1;
            }
            saw_record = true;
            record_context(PevcapReplayRecord::Before(&record), host);
            match record.direction {
                PevcapDirection::LinkUp => host.ingest_link_up(LinkInfo {
                    monotonic_ms: record.monotonic_ms,
                    max_write_len: record.link_max_write_len,
                }),
                PevcapDirection::LinkDown => host.ingest_link_down(),
                PevcapDirection::Inbound => {
                    replay_pevcap_notification(&record, mode, host, outputs);
                }
                PevcapDirection::Outbound => {}
            }
            record_context(PevcapReplayRecord::After(&record), host);
            host.drain_outputs_into(outputs);
            if record.direction != PevcapDirection::Outbound {
                stats.replay_input_count += 1;
            }
        }

        if !saw_record && contains_link_up != Some(true) {
            // A stream cannot look ahead without retaining records. Normal
            // captures begin with LinkUp; this preserves the existing
            // synthetic-link behavior for captures that omit it.
            host.ingest_link_up(LinkInfo {
                monotonic_ms: MonotonicTimestamp::new(0),
                max_write_len: write_limit,
            });
            host.drain_outputs_into(outputs);
            stats.replay_input_count += 1;
        }

        Ok(stats)
    }

    /// Replays records while collecting semantic events without retaining the
    /// capture in memory.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapReplayError`] when a record cannot be decoded or the
    /// replay produces more output than the bounded semantic collector allows.
    pub fn replay_semantic_events<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        session: S,
    ) -> Result<(Vec<DeviceEvent>, PevcapReplayStats), PevcapReplayError>
    where
        S: ProtocolSession,
    {
        self.replay_semantic_events_inner(mode, session, None, |_, _| {})
    }

    /// Replays semantic events using a preflight result that says whether the
    /// capture contains an explicit `LinkUp` record.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapReplayError`] when a record cannot be decoded or the
    /// replay produces more output than the bounded semantic collector allows.
    pub fn replay_semantic_events_with_known_link_up<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        session: S,
        contains_link_up: bool,
    ) -> Result<(Vec<DeviceEvent>, PevcapReplayStats), PevcapReplayError>
    where
        S: ProtocolSession,
    {
        self.replay_semantic_events_inner(mode, session, Some(contains_link_up), |_, _| {})
    }

    /// Collects semantic events with caller-owned context around each original record.
    ///
    /// The callback receives Before and After once for each record, including outbound
    /// writes. Before follows any synthetic link-up; After follows the complete input,
    /// including all notification chunks.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapReplayError`] for invalid records or bounded output overflow.
    pub fn replay_semantic_events_with_record_context<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        session: S,
        contains_link_up: bool,
        record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    ) -> Result<(Vec<DeviceEvent>, PevcapReplayStats), PevcapReplayError>
    where
        S: ProtocolSession,
    {
        self.replay_semantic_events_inner(mode, session, Some(contains_link_up), record_context)
    }

    fn replay_semantic_events_inner<S>(
        &mut self,
        mode: PevcapReplayMode<'_>,
        session: S,
        contains_link_up: Option<bool>,
        mut record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    ) -> Result<(Vec<DeviceEvent>, PevcapReplayStats), PevcapReplayError>
    where
        S: ProtocolSession,
    {
        let write_limit = self.header().write_limit;
        let mut host = HostSession::new(session);
        let mut outputs = Vec::new();
        let mut events = Vec::new();
        let mut stats = PevcapReplayStats::default();
        let mut saw_record = false;

        while let Some(record) = self.next_record()? {
            stats.max_notification_len =
                stats
                    .max_notification_len
                    .max(if record.direction == PevcapDirection::Inbound {
                        record.bytes.len()
                    } else {
                        0
                    });
            if !saw_record
                && record.direction != PevcapDirection::LinkUp
                && contains_link_up != Some(true)
            {
                host.ingest_link_up(LinkInfo {
                    monotonic_ms: MonotonicTimestamp::new(0),
                    max_write_len: write_limit,
                });
                drain_semantic_events_checked(
                    &mut host,
                    &mut outputs,
                    &mut events,
                    DEFAULT_REPLAY_OUTPUT_LIMIT,
                )?;
                stats.replay_input_count += 1;
            }
            saw_record = true;
            record_context(PevcapReplayRecord::Before(&record), &mut host);
            match record.direction {
                PevcapDirection::LinkUp => host.ingest_link_up(LinkInfo {
                    monotonic_ms: record.monotonic_ms,
                    max_write_len: record.link_max_write_len,
                }),
                PevcapDirection::LinkDown => host.ingest_link_down(),
                PevcapDirection::Inbound => {
                    replay_pevcap_notification_semantic_checked(
                        &record,
                        mode,
                        &mut host,
                        &mut outputs,
                        &mut events,
                        DEFAULT_REPLAY_OUTPUT_LIMIT,
                    )?;
                }
                PevcapDirection::Outbound => {}
            }
            record_context(PevcapReplayRecord::After(&record), &mut host);
            drain_semantic_events_checked(
                &mut host,
                &mut outputs,
                &mut events,
                DEFAULT_REPLAY_OUTPUT_LIMIT,
            )?;
            if record.direction != PevcapDirection::Outbound {
                stats.replay_input_count += 1;
            }
        }

        if !saw_record && contains_link_up != Some(true) {
            host.ingest_link_up(LinkInfo {
                monotonic_ms: MonotonicTimestamp::new(0),
                max_write_len: write_limit,
            });
            drain_semantic_events_checked(
                &mut host,
                &mut outputs,
                &mut events,
                DEFAULT_REPLAY_OUTPUT_LIMIT,
            )?;
            stats.replay_input_count += 1;
        }

        Ok((events, stats))
    }
}

#[cfg(feature = "serde")]
fn read_stream_exact<R: Read>(
    reader: &mut R,
    len: usize,
    section: PevcapBinarySection,
) -> Result<Vec<u8>, PevcapBinaryError> {
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            PevcapBinaryError::Truncated { section }
        } else {
            PevcapBinaryError::Io(error)
        }
    })?;
    Ok(bytes)
}

#[cfg(feature = "serde")]
fn read_stream_u16<R: Read>(
    reader: &mut R,
    section: PevcapBinarySection,
) -> Result<u16, PevcapBinaryError> {
    let bytes = read_stream_exact(reader, 2, section)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[cfg(feature = "serde")]
fn read_stream_u32<R: Read>(
    reader: &mut R,
    section: PevcapBinarySection,
) -> Result<u32, PevcapBinaryError> {
    let bytes = read_stream_exact(reader, 4, section)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[cfg(feature = "serde")]
fn read_stream_len_prefixed<R: Read>(
    reader: &mut R,
    section: PevcapBinarySection,
) -> Result<Vec<u8>, PevcapBinaryError> {
    let len = read_stream_u32(reader, section)? as usize;
    if len > PEVCAP_MAX_STREAM_PAYLOAD_BYTES {
        return Err(PevcapBinaryError::PayloadTooLarge {
            section,
            len,
            max: PEVCAP_MAX_STREAM_PAYLOAD_BYTES,
        });
    }
    read_stream_exact(reader, len, section)
}

#[cfg(feature = "serde")]
fn read_stream_trailing_len<R: Read>(reader: &mut R) -> Result<usize, PevcapBinaryError> {
    let mut buffer = [0_u8; 4096];
    let mut total = 0_usize;
    loop {
        let read = reader.read(&mut buffer).map_err(PevcapBinaryError::Io)?;
        if read == 0 {
            return Ok(total);
        }
        total = total.saturating_add(read);
    }
}

#[cfg(feature = "serde")]
fn read_stream_jsonl_line<R: BufRead>(
    reader: &mut R,
    line: &mut String,
) -> Result<usize, PevcapJsonlError> {
    let mut bytes = Vec::new();
    loop {
        let chunk = reader.fill_buf().map_err(PevcapJsonlError::Io)?;
        if chunk.is_empty() {
            break;
        }
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(chunk.len(), |index| index + 1);
        if bytes.len().saturating_add(take) > PEVCAP_MAX_JSONL_LINE_BYTES {
            return Err(PevcapJsonlError::LineTooLong {
                max: PEVCAP_MAX_JSONL_LINE_BYTES,
            });
        }
        bytes.extend_from_slice(&chunk[..take]);
        reader.consume(take);
        if newline.is_some() {
            break;
        }
    }
    if bytes.is_empty() {
        line.clear();
        return Ok(0);
    }
    *line = String::from_utf8(bytes)
        .map_err(|error| PevcapJsonlError::Io(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    Ok(line.len())
}

/// Direction of a captured transport record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PevcapDirection {
    /// Link became available to the host.
    LinkUp,

    /// Link became unavailable to the host.
    LinkDown,

    /// Data flowed from the peripheral to the host.
    Inbound,

    /// Data flowed from the host to the peripheral.
    Outbound,
}

/// Current protocol, model and firmware metadata embedded in the capture header.
///
/// Presence is authoritative: an identity without a protocol family explicitly
/// marks protocol identity unavailable. It must not be replaced by historical
/// route annotations when selecting an automatic replay decoder. A producer
/// invalidating prior proof clears model and firmware along with the protocol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PevcapResolvedIdentity {
    /// Resolved protocol family, when known.
    pub protocol_family: Option<ProtocolFamily>,

    /// Resolved model name, when known.
    pub model: Option<VerifiedValue<String>>,

    /// Resolved firmware string, when known.
    pub firmware: Option<VerifiedValue<String>>,
}

/// PEVCAP capture header metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PevcapHeader {
    /// Wall-clock start time in Unix milliseconds.
    pub wall_clock_start_unix_ms: WallClockUnixTimestamp,

    /// Platform identifier recorded by the capture producer.
    pub platform_id: String,

    /// Maximum transport write length observed at capture time.
    pub write_limit: Option<TransportWriteLimit>,

    /// Advertised service UUIDs observed during discovery.
    pub advertised_services: ArrayVec<GattChannel, PEVCAP_MAX_ADVERTISED_SERVICES>,

    /// GATT fingerprints observed during discovery.
    pub gatt_fingerprints: ArrayVec<GattFingerprint, PEVCAP_MAX_GATT_FINGERPRINTS>,

    /// Session key selected to talk to the device, even when identity remains unresolved.
    pub selected_session_key: Option<String>,

    /// Resolved device identity, when known.
    pub resolved_identity: Option<PevcapResolvedIdentity>,

    /// Resolver evidence recorded alongside the selected session.
    pub resolver_evidence: ArrayVec<String, PEVCAP_MAX_RESOLVER_CONTEXT>,

    /// Resolver warnings recorded alongside the selected session.
    pub resolver_warnings: ArrayVec<String, PEVCAP_MAX_RESOLVER_CONTEXT>,

    /// Version of the Cutout library that produced the capture.
    pub library_version: String,

    /// SHA-256 fingerprint of the canonical registry used to resolve the capture.
    pub registry_hash: [u8; 32],

    /// Human annotations attached to the capture.
    pub annotations: ArrayVec<String, PEVCAP_MAX_ANNOTATIONS>,
}

impl PevcapHeader {
    /// Creates a header after validating the bounded metadata fields.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapHeaderError::TooManyItems`] when any bounded header
    /// list exceeds the format bound.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        wall_clock_start_unix_ms: WallClockUnixTimestamp,
        platform_id: impl Into<String>,
        write_limit: Option<TransportWriteLimit>,
        advertised_services: &[GattChannel],
        gatt_fingerprints: &[GattFingerprint],
        selected_session_key: Option<&str>,
        resolved_identity: Option<PevcapResolvedIdentity>,
        library_version: impl Into<String>,
        registry_hash: [u8; 32],
        annotations: &[&str],
    ) -> Result<Self, PevcapHeaderError> {
        Ok(Self {
            wall_clock_start_unix_ms,
            platform_id: platform_id.into(),
            write_limit,
            advertised_services: collect_bounded(
                advertised_services,
                PEVCAP_MAX_ADVERTISED_SERVICES,
                PevcapHeaderField::AdvertisedServices,
            )?,
            gatt_fingerprints: collect_bounded(
                gatt_fingerprints,
                PEVCAP_MAX_GATT_FINGERPRINTS,
                PevcapHeaderField::GattFingerprints,
            )?,
            selected_session_key: selected_session_key.map(str::to_owned),
            resolved_identity,
            resolver_evidence: ArrayVec::new(),
            resolver_warnings: ArrayVec::new(),
            library_version: library_version.into(),
            registry_hash,
            annotations: collect_bounded_strings(
                annotations,
                PEVCAP_MAX_ANNOTATIONS,
                PevcapHeaderField::Annotations,
            )?,
        })
    }

    /// Returns a copy of this header with resolver evidence attached.
    ///
    /// This keeps the constructor stable for older fixtures while allowing
    /// live capture paths to record typed resolver context.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapHeaderError::TooManyItems`] if the supplied resolver
    /// evidence or warning lists exceed the PEVCAP header bound.
    pub fn with_resolver_context(
        mut self,
        resolver_evidence: &[&str],
        resolver_warnings: &[&str],
    ) -> Result<Self, PevcapHeaderError> {
        self.resolver_evidence = collect_bounded_strings(
            resolver_evidence,
            PEVCAP_MAX_RESOLVER_CONTEXT,
            PevcapHeaderField::ResolverEvidence,
        )?;
        self.resolver_warnings = collect_bounded_strings(
            resolver_warnings,
            PEVCAP_MAX_RESOLVER_CONTEXT,
            PevcapHeaderField::ResolverWarnings,
        )?;
        Ok(self)
    }

    /// Serializes the PEVCAP JSONL header line.
    ///
    /// # Errors
    ///
    /// Returns an error if the header cannot be serialized as JSON.
    #[cfg(feature = "serde")]
    pub fn to_jsonl_line(&self) -> Result<String, PevcapJsonlError> {
        serde_json::to_string(&PevcapJsonlLine::Header {
            magic: PEVCAP_MAGIC,
            version: PevcapFormatVersion::current(),
            header: PevcapHeaderJson::from(self),
        })
        .map_err(PevcapJsonlError::Serialize)
    }
}

/// PEVCAP header validation error.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum PevcapHeaderError {
    /// A bounded header list exceeded the allowed capacity.
    #[error("{field:?} has {len} items but the format only allows {max}")]
    TooManyItems {
        /// Header field that exceeded its bound.
        field: PevcapHeaderField,

        /// Number of items observed.
        len: usize,

        /// Maximum allowed items.
        max: usize,
    },
}

/// Bounded header field identifier for error reporting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PevcapHeaderField {
    /// Advertised services observed during discovery.
    AdvertisedServices,

    /// GATT fingerprints observed during discovery.
    GattFingerprints,

    /// Resolver evidence recorded in the header.
    ResolverEvidence,

    /// Resolver warnings recorded in the header.
    ResolverWarnings,

    /// Free-form capture annotations.
    Annotations,
}

fn collect_bounded<T: Clone, const N: usize>(
    items: &[T],
    max: usize,
    field: PevcapHeaderField,
) -> Result<ArrayVec<T, N>, PevcapHeaderError> {
    if items.len() > max {
        return Err(PevcapHeaderError::TooManyItems {
            field,
            len: items.len(),
            max,
        });
    }

    let mut collected = ArrayVec::new();
    for item in items {
        let pushed = collected.try_push(item.clone());
        debug_assert!(pushed.is_ok());
    }
    Ok(collected)
}

fn collect_bounded_strings<const N: usize>(
    items: &[&str],
    max: usize,
    field: PevcapHeaderField,
) -> Result<ArrayVec<String, N>, PevcapHeaderError> {
    if items.len() > max {
        return Err(PevcapHeaderError::TooManyItems {
            field,
            len: items.len(),
            max,
        });
    }

    let mut collected = ArrayVec::new();
    for item in items {
        let pushed = collected.try_push((*item).to_owned());
        debug_assert!(pushed.is_ok());
    }
    Ok(collected)
}

/// Native write identity, allocated monotonically within one connection.
///
/// Receipts for the same write retain this ID; a new connection may restart it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(Deserialize, Serialize), serde(transparent))]
pub struct PevcapNativeWriteId(u64);

impl PevcapNativeWriteId {
    /// Wraps the ID assigned by the native transport sink.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the connection-local native write ID.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Native transport disposition, never a wheel acknowledgement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(rename_all = "snake_case")
)]
pub enum PevcapWriteDisposition {
    /// Presented for native queue admission; acceptance is not confirmed.
    Queued,
    /// Submitted to the platform write API; delivery is not confirmed.
    Submitted,
    /// Rejected by the native transport sink.
    Rejected,
    /// Cancelled before submission to the platform write API.
    Cancelled,
}

impl PevcapWriteDisposition {
    /// Folds chunk receipts into one transport disposition.
    ///
    /// A sink rejection outranks every other chunk. A cancel mixed with a
    /// submission is also a rejection: at least one fragment reached the
    /// platform, so the write was not cancelled before submission. A cancel
    /// with no submission stays cancelled. A queued chunk stays queued until
    /// every chunk is submitted. An empty write is rejected.
    #[must_use]
    pub fn aggregate(chunks: &[Self]) -> Self {
        if chunks.is_empty() || chunks.contains(&Self::Rejected) {
            return Self::Rejected;
        }
        let cancelled = chunks.contains(&Self::Cancelled);
        let submitted = chunks.contains(&Self::Submitted);
        if cancelled && submitted {
            return Self::Rejected;
        }
        if cancelled {
            return Self::Cancelled;
        }
        if chunks.contains(&Self::Queued) {
            return Self::Queued;
        }
        Self::Submitted
    }
}

/// Fixed-size receipt metadata correlated with an outbound native write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(Deserialize, Serialize))]
pub struct PevcapWriteReceipt {
    /// Native sink identity scoped to the current connection.
    pub write_id: PevcapNativeWriteId,
    /// Observed native transport outcome, not a wheel acknowledgement.
    pub disposition: PevcapWriteDisposition,
}

/// Owned capture record for PEVCAP files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PevcapRecord {
    /// Relative monotonic timestamp in milliseconds.
    pub monotonic_ms: MonotonicTimestamp,

    /// Transport direction for this record.
    pub direction: PevcapDirection,

    /// Characteristic that produced or consumed the bytes.
    pub characteristic: GattChannel,

    /// Optional service UUID associated with the record.
    pub service: Option<GattChannel>,

    /// Write mode, when the record is an outbound write.
    pub write_mode: Option<WriteMode>,

    /// Negotiated maximum write length, when this is a link-up record.
    pub link_max_write_len: Option<TransportWriteLimit>,

    /// Optional request target metadata for outbound correlation.
    pub target: Option<RequestTarget>,

    /// Optional native transport receipt for an outbound write.
    /// Absence means unknown submission status, when no host receipt was observed.
    pub write_receipt: Option<PevcapWriteReceipt>,

    /// Exact bytes captured for the record.
    pub bytes: Bytes,

    /// Typed protocol-native telemetry decoded from the same inbound notification.
    pub telemetry: Option<RawTelemetryReadback>,

    /// Semantic telemetry snapshot associated with this notification.
    pub semantic_telemetry: Option<PevcapSemanticTelemetry>,

    /// Latest phone location sample when this BLE record was received.
    pub phone_location: Option<PevcapPhoneLocation>,
}

/// Provenance of a semantic telemetry snapshot attached to a capture event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(Deserialize, Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum PevcapTelemetryProvenance {
    /// Snapshot emitted by the Rust live session while ingesting this event.
    LiveSession,
    /// Snapshot derived by replaying captured protocol evidence.
    Replay,
}

/// Versioned semantic snapshot serialized by Rust and correlated to its source event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PevcapSemanticTelemetry {
    /// Snapshot observation time, independent of the event receipt time.
    pub observed_at_ms: Option<MonotonicTimestamp>,
    /// Whether this came from live session processing or a later replay.
    pub provenance: PevcapTelemetryProvenance,
    /// Version of the typed snapshot JSON contract.
    pub snapshot_schema_version: u16,
    /// Rust library version that produced or replayed the snapshot.
    pub library_version: String,
    /// JSON object containing the Rust-owned typed snapshot.
    pub snapshot_json: String,
}

/// Full-precision Core Location sample correlated with a PEVCAP record.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug)]
pub struct PevcapPhoneLocation {
    /// Sample timestamp reported by the mobile platform.
    pub wall_clock_unix_ms: u64,
    /// WGS84 latitude in degrees.
    #[cfg_attr(feature = "serde", serde(with = "serde_float_bits"))]
    pub latitude_degrees: f64,
    /// WGS84 longitude in degrees.
    #[cfg_attr(feature = "serde", serde(with = "serde_float_bits"))]
    pub longitude_degrees: f64,
    /// Altitude above mean sea level in meters.
    #[cfg_attr(feature = "serde", serde(with = "serde_float_bits"))]
    pub altitude_meters: f64,
    /// Horizontal accuracy in meters, when Core Location reported it.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub horizontal_accuracy_meters: Option<f64>,
    /// Vertical accuracy in meters, when Core Location reported it.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub vertical_accuracy_meters: Option<f64>,
    /// Platform-reported speed in meters per second, when available.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub speed_meters_per_second: Option<f64>,
    /// Platform-reported speed accuracy in meters per second, when available.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub speed_accuracy_meters_per_second: Option<f64>,
    /// Platform-reported direction of travel in degrees, when available.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub course_degrees: Option<f64>,
    /// Platform-reported course accuracy in degrees, when available.
    #[cfg_attr(feature = "serde", serde(default, with = "serde_optional_float_bits"))]
    pub course_accuracy_degrees: Option<f64>,
}

#[cfg(feature = "serde")]
mod serde_float_bits {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
    use std::ops::Deref;

    pub(super) fn serialize<S, T>(value: T, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        T: Deref<Target = f64>,
    {
        if value.is_finite() {
            serializer.serialize_f64(*value)
        } else {
            serializer.serialize_str(&format!("f64:0x{:016x}", value.to_bits()))
        }
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<f64, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = EncodedF64::deserialize(deserializer)?;
        Ok(value.0)
    }

    pub(super) struct EncodedF64(pub(super) f64);

    impl Serialize for EncodedF64 {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            serialize(&self.0, serializer)
        }
    }

    impl<'de> Deserialize<'de> for EncodedF64 {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            struct FloatBitsVisitor;

            impl de::Visitor<'_> for FloatBitsVisitor {
                type Value = f64;

                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("a finite JSON number or an f64 bit-pattern string")
                }

                fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
                    Ok(value)
                }

                fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                    value.to_string().parse().map_err(de::Error::custom)
                }

                fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                    value.to_string().parse().map_err(de::Error::custom)
                }

                fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
                where
                    E: de::Error,
                {
                    let bits = value
                        .strip_prefix("f64:0x")
                        .ok_or_else(|| E::custom("expected f64:0x bit-pattern string"))?;
                    if bits.len() != 16 {
                        return Err(E::custom("f64 bit-pattern must contain 16 hex digits"));
                    }
                    u64::from_str_radix(bits, 16)
                        .map(f64::from_bits)
                        .map_err(E::custom)
                }
            }

            deserializer.deserialize_any(FloatBitsVisitor).map(Self)
        }
    }
}

#[cfg(feature = "serde")]
mod serde_optional_float_bits {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::ops::Deref;

    use super::serde_float_bits::EncodedF64;

    pub(super) fn serialize<S, T>(value: T, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        T: Deref<Target = Option<f64>>,
    {
        value
            .as_ref()
            .map(|value| EncodedF64(*value))
            .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<EncodedF64>::deserialize(deserializer).map(|value| value.map(|value| value.0))
    }
}

/// A required-field failure while canonicalizing a phone-location observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum PevcapPhoneLocationError {
    /// The platform did not provide a usable source timestamp.
    #[error("phone location is missing a source timestamp")]
    MissingWallClockTimestamp,

    /// The latitude is not a finite WGS84 latitude.
    #[error("phone location latitude is outside [-90, 90]")]
    InvalidLatitude,

    /// The longitude is not a finite WGS84 longitude.
    #[error("phone location longitude is outside [-180, 180]")]
    InvalidLongitude,

    /// The altitude is not finite.
    #[error("phone location altitude is not finite")]
    InvalidAltitude,
}

impl PevcapPhoneLocation {
    /// Canonicalizes a platform observation without mutating the raw capture record.
    ///
    /// Coordinates, altitude, and source time are required. Core Location's negative or
    /// non-finite optional sentinels are represented as typed absence. This policy is shared by
    /// live mobile ingestion and PEVCAP route import; callers that need to retain forensic input
    /// should keep the original [`PevcapPhoneLocation`] alongside the canonical result.
    ///
    /// # Errors
    ///
    /// Returns a typed error when a required field cannot describe a location observation.
    pub fn canonical(self) -> Result<Self, PevcapPhoneLocationError> {
        if self.wall_clock_unix_ms == 0 {
            return Err(PevcapPhoneLocationError::MissingWallClockTimestamp);
        }
        if !self.latitude_degrees.is_finite() || !(-90.0..=90.0).contains(&self.latitude_degrees) {
            return Err(PevcapPhoneLocationError::InvalidLatitude);
        }
        if !self.longitude_degrees.is_finite()
            || !(-180.0..=180.0).contains(&self.longitude_degrees)
        {
            return Err(PevcapPhoneLocationError::InvalidLongitude);
        }
        if !self.altitude_meters.is_finite() {
            return Err(PevcapPhoneLocationError::InvalidAltitude);
        }

        Ok(Self {
            horizontal_accuracy_meters: canonical_non_negative_finite(
                self.horizontal_accuracy_meters,
            ),
            vertical_accuracy_meters: canonical_non_negative_finite(self.vertical_accuracy_meters),
            speed_meters_per_second: canonical_non_negative_finite(self.speed_meters_per_second),
            speed_accuracy_meters_per_second: canonical_non_negative_finite(
                self.speed_accuracy_meters_per_second,
            ),
            course_degrees: canonical_course(self.course_degrees),
            course_accuracy_degrees: canonical_non_negative_finite(self.course_accuracy_degrees),
            ..self
        })
    }
}

/// A first-class Core Location observation in a PEVCAP capture.
///
/// The monotonic timestamp is when the platform delivered the observation to the capture
/// boundary. The nested phone location retains the source timestamp reported by Core Location.
/// Keeping both timestamps makes delayed and batched delivery observable without coupling the
/// location stream to transport notification records.
#[derive(Clone, Copy, Debug)]
pub struct PevcapLocationSample {
    /// Capture-relative receipt time.
    pub receipt_monotonic_ms: MonotonicTimestamp,

    /// Calibrated capture-relative source time, when a callback clock anchor was available.
    pub source_monotonic_offset_ms: Option<i64>,

    /// Source observation and its source wall-clock timestamp.
    pub location: PevcapPhoneLocation,

    /// Exact source timestamp in Unix seconds, when supplied by the platform.
    pub source_timestamp_unix_seconds: Option<f64>,

    /// Whether Core Location marked this observation as software-simulated, when available.
    pub simulated: Option<bool>,

    /// Whether Core Location marked this observation as produced by an accessory, when available.
    pub produced_by_accessory: Option<bool>,
}

impl PartialEq for PevcapLocationSample {
    fn eq(&self, other: &Self) -> bool {
        self.receipt_monotonic_ms == other.receipt_monotonic_ms
            && self.source_monotonic_offset_ms == other.source_monotonic_offset_ms
            && self.location == other.location
            && option_f64_bits_eq(
                self.source_timestamp_unix_seconds,
                other.source_timestamp_unix_seconds,
            )
            && self.simulated == other.simulated
            && self.produced_by_accessory == other.produced_by_accessory
    }
}

impl Eq for PevcapLocationSample {}

/// Calibrates a Core Location source timestamp against its callback's monotonic and wall-clock
/// anchors, relative to capture start.
///
/// A source observation may predate capture start even though its callback arrives afterward;
/// negative offsets are therefore preserved. `None` means the calibrated offset cannot fit in
/// the persisted signed millisecond representation.
#[must_use]
pub fn calibrate_location_source_offset_ms(
    capture_started_at: MonotonicTimestamp,
    receipt_monotonic_ms: MonotonicTimestamp,
    receipt_wall_clock_unix_ms: u64,
    source_wall_clock_unix_ms: u64,
) -> Option<i64> {
    let offset = i128::from(receipt_monotonic_ms.get()) + i128::from(source_wall_clock_unix_ms)
        - i128::from(receipt_wall_clock_unix_ms)
        - i128::from(capture_started_at.get());
    i64::try_from(offset).ok()
}

/// Converts a positive finite Unix timestamp in seconds into persisted whole milliseconds.
#[must_use]
pub fn unix_milliseconds_from_seconds(timestamp: f64) -> Option<u64> {
    if !timestamp.is_finite() || timestamp <= 0.0 {
        return None;
    }

    let duration = std::time::Duration::try_from_secs_f64(timestamp).ok()?;
    let milliseconds = u64::try_from(duration.as_millis()).ok()?;
    (milliseconds > 0).then_some(milliseconds)
}

impl PevcapLocationSample {
    /// Creates a validated first-class location observation.
    ///
    /// # Errors
    ///
    /// Returns the same typed error used by the phone-location boundary when required fields are
    /// invalid. Optional Core Location sentinel values become typed absence.
    pub fn new(
        receipt_monotonic_ms: MonotonicTimestamp,
        location: PevcapPhoneLocation,
        simulated: Option<bool>,
        produced_by_accessory: Option<bool>,
    ) -> Result<Self, PevcapPhoneLocationError> {
        Ok(Self {
            receipt_monotonic_ms,
            source_monotonic_offset_ms: None,
            location: location.canonical()?,
            source_timestamp_unix_seconds: None,
            simulated,
            produced_by_accessory,
        })
    }

    /// Retains a raw platform observation for capture before semantic validation.
    ///
    /// Use this at ingestion boundaries where rejected source values must remain available as
    /// evidence. Consumers that need a usable route point must validate `location` separately.
    #[must_use]
    pub const fn from_raw_observation(
        receipt_monotonic_ms: MonotonicTimestamp,
        location: PevcapPhoneLocation,
        simulated: Option<bool>,
        produced_by_accessory: Option<bool>,
    ) -> Self {
        Self {
            receipt_monotonic_ms,
            source_monotonic_offset_ms: None,
            location,
            source_timestamp_unix_seconds: None,
            simulated,
            produced_by_accessory,
        }
    }

    /// Sets the source timestamp calibrated from a callback's monotonic/wall-clock anchor.
    #[must_use]
    pub const fn with_source_monotonic_offset_ms(mut self, offset_ms: Option<i64>) -> Self {
        self.source_monotonic_offset_ms = offset_ms;
        self
    }

    /// Retains the original source timestamp independently from its normalized wall-clock value.
    #[must_use]
    pub fn with_source_timestamp_unix_seconds(mut self, timestamp: Option<f64>) -> Self {
        self.source_timestamp_unix_seconds = timestamp;
        self
    }

    /// Returns the standalone JSONL line used by the streaming capture writer.
    ///
    /// # Errors
    ///
    /// Returns an error if the sample cannot be serialized as JSON.
    #[cfg(feature = "serde")]
    pub fn to_jsonl_line(&self) -> Result<String, PevcapJsonlError> {
        serde_json::to_string(&PevcapJsonlLine::Location {
            location: PevcapLocationJson::from(self),
        })
        .map_err(PevcapJsonlError::Serialize)
    }
}

/// Why a structurally decoded PEVCAP location could not become a canonical sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PevcapLocationRejection {
    /// Unmodified source observation, including its receipt and calibrated timestamps.
    pub observation: PevcapLocationSample,

    /// Canonicalization failure for the source location.
    pub reason: PevcapPhoneLocationError,
}

fn canonical_non_negative_finite(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

fn canonical_course(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0 && *value < 360.0)
}

impl PartialEq for PevcapPhoneLocation {
    fn eq(&self, other: &Self) -> bool {
        self.wall_clock_unix_ms == other.wall_clock_unix_ms
            && self.latitude_degrees.to_bits() == other.latitude_degrees.to_bits()
            && self.longitude_degrees.to_bits() == other.longitude_degrees.to_bits()
            && self.altitude_meters.to_bits() == other.altitude_meters.to_bits()
            && option_f64_bits_eq(
                self.horizontal_accuracy_meters,
                other.horizontal_accuracy_meters,
            )
            && option_f64_bits_eq(
                self.vertical_accuracy_meters,
                other.vertical_accuracy_meters,
            )
            && option_f64_bits_eq(self.speed_meters_per_second, other.speed_meters_per_second)
            && option_f64_bits_eq(
                self.speed_accuracy_meters_per_second,
                other.speed_accuracy_meters_per_second,
            )
            && option_f64_bits_eq(self.course_degrees, other.course_degrees)
            && option_f64_bits_eq(self.course_accuracy_degrees, other.course_accuracy_degrees)
    }
}

impl Eq for PevcapPhoneLocation {}

fn option_f64_bits_eq(left: Option<f64>, right: Option<f64>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left.to_bits() == right.to_bits(),
        (None, None) => true,
        _ => false,
    }
}

impl PevcapRecord {
    /// Attaches protocol-native telemetry decoded from this notification.
    #[must_use]
    pub fn with_telemetry(mut self, telemetry: RawTelemetryReadback) -> Self {
        self.telemetry = Some(telemetry);
        self
    }

    /// Attaches the semantic snapshot produced for this notification.
    #[must_use]
    pub fn with_semantic_telemetry(mut self, telemetry: PevcapSemanticTelemetry) -> Self {
        self.semantic_telemetry = Some(telemetry);
        self
    }

    /// Attaches the latest phone location sample to this notification.
    #[must_use]
    pub fn with_phone_location(mut self, location: PevcapPhoneLocation) -> Self {
        self.phone_location = Some(location);
        self
    }

    /// Creates a link-up lifecycle record.
    #[must_use]
    pub fn link_up(
        monotonic_ms: MonotonicTimestamp,
        max_write_len: Option<TransportWriteLimit>,
    ) -> Self {
        Self {
            monotonic_ms,
            direction: PevcapDirection::LinkUp,
            characteristic: GattChannel::from_bytes([0; 16]),
            service: None,
            write_mode: None,
            link_max_write_len: max_write_len,
            target: None,
            write_receipt: None,
            bytes: Bytes::new(),
            telemetry: None,
            semantic_telemetry: None,
            phone_location: None,
        }
    }

    /// Creates a link-down lifecycle record.
    #[must_use]
    pub fn link_down(monotonic_ms: MonotonicTimestamp) -> Self {
        Self {
            monotonic_ms,
            direction: PevcapDirection::LinkDown,
            characteristic: GattChannel::from_bytes([0; 16]),
            service: None,
            write_mode: None,
            link_max_write_len: None,
            target: None,
            write_receipt: None,
            bytes: Bytes::new(),
            telemetry: None,
            semantic_telemetry: None,
            phone_location: None,
        }
    }

    /// Creates an outbound write record.
    #[must_use]
    pub fn outbound_write(
        monotonic_ms: MonotonicTimestamp,
        characteristic: GattChannel,
        write_mode: WriteMode,
        bytes: impl Into<Bytes>,
    ) -> Self {
        Self {
            monotonic_ms,
            direction: PevcapDirection::Outbound,
            characteristic,
            service: None,
            write_mode: Some(write_mode),
            link_max_write_len: None,
            target: None,
            write_receipt: None,
            bytes: bytes.into(),
            telemetry: None,
            semantic_telemetry: None,
            phone_location: None,
        }
    }

    /// Creates an outbound write record with explicit request target metadata.
    #[must_use]
    pub fn targeted_outbound_write(
        monotonic_ms: MonotonicTimestamp,
        characteristic: GattChannel,
        write_mode: WriteMode,
        bytes: impl Into<Bytes>,
        target: RequestTarget,
    ) -> Self {
        Self {
            target: Some(target),
            ..Self::outbound_write(monotonic_ms, characteristic, write_mode, bytes)
        }
    }

    /// Creates an inbound notification record.
    #[must_use]
    pub fn inbound_notification(
        monotonic_ms: MonotonicTimestamp,
        characteristic: GattChannel,
        service: GattChannel,
        bytes: impl Into<Bytes>,
    ) -> Self {
        Self {
            monotonic_ms,
            direction: PevcapDirection::Inbound,
            characteristic,
            service: Some(service),
            write_mode: None,
            link_max_write_len: None,
            target: None,
            write_receipt: None,
            bytes: bytes.into(),
            telemetry: None,
            semantic_telemetry: None,
            phone_location: None,
        }
    }

    /// Serializes this record as one PEVCAP JSONL line.
    ///
    /// # Errors
    ///
    /// Returns an error if the record cannot be serialized as JSON.
    #[cfg(feature = "serde")]
    pub fn to_jsonl_line(&self) -> Result<String, PevcapJsonlError> {
        serde_json::to_string(&PevcapJsonlLine::Record {
            record: PevcapRecordJson::from(self),
        })
        .map_err(PevcapJsonlError::Serialize)
    }
}

#[cfg(feature = "serde")]
impl CaptureSettingsObservation {
    /// Serializes a validated worksheet snapshot as one existing-format event line.
    ///
    /// # Errors
    /// Returns structural validation or serialization failure.
    pub fn to_jsonl_line(&self) -> Result<String, PevcapJsonlError> {
        self.validate()
            .map_err(PevcapJsonlError::SettingsObservation)?;
        serde_json::to_string(&PevcapJsonlLine::SettingsObservation {
            observation: self.clone(),
        })
        .map_err(PevcapJsonlError::Serialize)
    }

    /// Decodes a worksheet event line and checks its evidence bounds.
    ///
    /// # Errors
    /// Returns a format or structural validation failure.
    pub fn from_jsonl_line(line: &str) -> Result<Self, PevcapJsonlError> {
        let parsed = serde_json::from_str::<PevcapJsonlLine>(line)
            .map_err(|source| PevcapJsonlError::Deserialize { line: 1, source })?;
        let PevcapJsonlLine::SettingsObservation { observation } = parsed else {
            return Err(PevcapJsonlError::MissingHeader);
        };
        observation
            .validate()
            .map_err(PevcapJsonlError::SettingsObservation)?;
        Ok(observation)
    }
}

/// Versioned PEVCAP capture envelope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PevcapCapture {
    /// File format version.
    pub version: PevcapFormatVersion,

    /// Header metadata for the capture.
    pub header: PevcapHeader,

    /// Ordered transport records.
    pub records: Vec<PevcapRecord>,

    /// Ordered first-class Core Location observations.
    pub locations: Vec<PevcapLocationSample>,

    /// Independent user-reported settings snapshots.
    pub settings_observations: Vec<CaptureSettingsObservation>,
}

impl PevcapCapture {
    /// Creates a capture envelope using the current format version.
    #[must_use]
    pub fn new(header: PevcapHeader, records: Vec<PevcapRecord>) -> Self {
        Self {
            version: PevcapFormatVersion::current(),
            header,
            records,
            locations: Vec::new(),
            settings_observations: Vec::new(),
        }
    }

    /// Creates a capture envelope with an independent location stream.
    #[must_use]
    pub fn new_with_locations(
        header: PevcapHeader,
        records: Vec<PevcapRecord>,
        locations: Vec<PevcapLocationSample>,
    ) -> Self {
        Self {
            version: PevcapFormatVersion::current(),
            header,
            records,
            locations,
            settings_observations: Vec::new(),
        }
    }

    /// Creates a capture containing all independent evidence streams.
    #[must_use]
    pub fn new_with_settings_observations(
        header: PevcapHeader,
        records: Vec<PevcapRecord>,
        locations: Vec<PevcapLocationSample>,
        settings_observations: Vec<CaptureSettingsObservation>,
    ) -> Self {
        Self {
            version: PevcapFormatVersion::current(),
            header,
            records,
            locations,
            settings_observations,
        }
    }

    /// Returns the number of independent location observations in this capture.
    #[must_use]
    pub fn location_count(&self) -> usize {
        self.locations.len()
    }

    /// Replays PEVCAP records directly through a host session using borrowed
    /// payload slices and caller-provided output storage.
    ///
    /// Outbound writes are preserved in PEVCAP for audit but are intentionally
    /// not replayed as host inputs.
    pub fn replay_into_host<S>(&self, host: &mut HostSession<S>, outputs: &mut Vec<SessionOutput>)
    where
        S: ProtocolSession,
    {
        self.replay_mode_into_host(PevcapReplayMode::Whole, host, outputs);
    }

    /// Replays with caller-owned context around each original record.
    ///
    /// Every record, including outbound audit writes, receives Before and After once.
    /// Before follows any synthetic link-up and precedes explicit link handling and
    /// notification chunking. After follows the complete record's host application.
    pub fn replay_with_record_context<S>(
        &self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
        record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    ) where
        S: ProtocolSession,
    {
        let result: Result<(), Infallible> =
            replay_pevcap_capture(self, host, record_context, |step, host| {
                match step {
                    PevcapReplayStep::Drain => host.drain_outputs_into(outputs),
                    PevcapReplayStep::Notification(record) => {
                        replay_pevcap_notification(record, mode, host, outputs);
                    }
                }
                Ok(())
            });
        match result {
            Ok(()) => {}
            Err(error) => match error {},
        }
    }

    /// Replays PEVCAP records directly through a host session, splitting each
    /// inbound notification into one-byte chunks.
    pub fn replay_one_byte_notifications_into_host<S>(
        &self,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
    ) where
        S: ProtocolSession,
    {
        self.replay_mode_into_host(PevcapReplayMode::OneByte, host, outputs);
    }

    /// Replays PEVCAP records directly through a host session, splitting each
    /// inbound notification by the provided chunk lengths.
    pub fn replay_notification_chunks_into_host<S>(
        &self,
        lengths: &[NotificationChunkLen],
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
    ) where
        S: ProtocolSession,
    {
        self.replay_mode_into_host(PevcapReplayMode::Lengths(lengths), host, outputs);
    }

    /// Counts host inputs represented by this capture's replay path.
    #[must_use]
    pub fn replay_input_count(&self) -> usize {
        usize::from(
            !self
                .records
                .iter()
                .any(|record| record.direction == PevcapDirection::LinkUp),
        )
        .saturating_add(
            self.records
                .iter()
                .filter(|record| record.direction != PevcapDirection::Outbound)
                .count(),
        )
    }

    /// Builds the deterministic arbitrary notification chunk plan for this
    /// capture without materializing owned replay records.
    #[must_use]
    pub fn arbitrary_notification_chunk_lengths(&self) -> Vec<NotificationChunkLen> {
        PevcapReplayStats {
            replay_input_count: 0,
            max_notification_len: self
                .records
                .iter()
                .filter_map(|record| {
                    (record.direction == PevcapDirection::Inbound).then_some(record.bytes.len())
                })
                .max()
                .unwrap_or(0),
        }
        .arbitrary_notification_chunk_lengths()
    }

    /// Compares whole-notification PEVCAP replay against one-byte and
    /// arbitrary notification chunk replay without materializing owned replay
    /// records.
    ///
    /// # Errors
    ///
    /// Returns [`SessionOutputError`] when replay produces more queued outputs
    /// than the session is configured to retain.
    pub fn compare_replay_chunks<S, F>(
        &self,
        mut make_session: F,
        arbitrary_lengths: &[NotificationChunkLen],
    ) -> Result<ReplayChunkComparison, SessionOutputError>
    where
        S: ProtocolSession,
        F: FnMut() -> S,
    {
        let whole =
            self.replay_semantic_events(HostSession::new(make_session()), PevcapReplayMode::Whole)?;
        let one_byte = self
            .replay_semantic_events(HostSession::new(make_session()), PevcapReplayMode::OneByte)?;
        let arbitrary = self.replay_semantic_events(
            HostSession::new(make_session()),
            PevcapReplayMode::Lengths(arbitrary_lengths),
        )?;

        Ok(ReplayChunkComparison {
            whole_semantic_events: SemanticEventCount::from_events(whole.len()),
            one_byte_semantic_events: SemanticEventCount::from_events(one_byte.len()),
            arbitrary_semantic_events: SemanticEventCount::from_events(arbitrary.len()),
            one_byte_matches: one_byte == whole,
            arbitrary_matches: arbitrary == whole,
        })
    }

    fn replay_semantic_events<S>(
        &self,
        mut host: HostSession<S>,
        mode: PevcapReplayMode<'_>,
    ) -> Result<Vec<DeviceEvent>, SessionOutputError>
    where
        S: ProtocolSession,
    {
        let mut outputs = Vec::new();
        let mut events = Vec::new();
        replay_pevcap_capture(
            self,
            &mut host,
            |_, _| {},
            |step, host| match step {
                PevcapReplayStep::Drain => drain_semantic_events_checked(
                    host,
                    &mut outputs,
                    &mut events,
                    DEFAULT_REPLAY_OUTPUT_LIMIT,
                ),
                PevcapReplayStep::Notification(record) => {
                    replay_pevcap_notification_semantic_checked(
                        record,
                        mode,
                        host,
                        &mut outputs,
                        &mut events,
                        DEFAULT_REPLAY_OUTPUT_LIMIT,
                    )
                }
            },
        )?;

        Ok(events)
    }

    fn replay_mode_into_host<S>(
        &self,
        mode: PevcapReplayMode<'_>,
        host: &mut HostSession<S>,
        outputs: &mut Vec<SessionOutput>,
    ) where
        S: ProtocolSession,
    {
        self.replay_with_record_context(mode, host, outputs, |_, _| {});
    }

    /// Serializes this capture as line-delimited JSON for review tooling.
    ///
    /// The first line is a PEVCAP header line, followed by transport records, locations, and
    /// reported settings. The owned capture API keeps those streams in separate vectors;
    /// use [`PevcapReader::next_event`] when physical JSONL interleaving matters.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapJsonlError::Serialize`] when JSON serialization fails.
    #[cfg(feature = "serde")]
    pub fn to_jsonl(&self) -> Result<String, PevcapJsonlError> {
        if !self.version.is_supported() {
            return Err(PevcapJsonlError::UnsupportedVersion {
                line: 1,
                version: self.version,
            });
        }
        ensure_settings_observation_count(self.settings_observations.len())
            .map_err(PevcapJsonlError::SettingsObservation)?;
        let mut output = serde_json::to_string(&PevcapJsonlLine::Header {
            magic: PEVCAP_MAGIC,
            version: self.version,
            header: PevcapHeaderJson::from(&self.header),
        })
        .map_err(PevcapJsonlError::Serialize)?;
        output.push('\n');
        for record in &self.records {
            output.push_str(&record.to_jsonl_line()?);
            output.push('\n');
        }
        for location in &self.locations {
            output.push_str(&location.to_jsonl_line()?);
            output.push('\n');
        }
        for observation in &self.settings_observations {
            output.push_str(&observation.to_jsonl_line()?);
            output.push('\n');
        }
        Ok(output)
    }

    /// Deserializes a capture from line-delimited JSON.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapJsonlError`] when the stream is malformed, missing a
    /// header, has the wrong magic/version, or violates PEVCAP header bounds.
    #[cfg(feature = "serde")]
    pub fn from_jsonl(input: &str) -> Result<Self, PevcapJsonlError> {
        let mut header = None;
        let mut version = None;
        let mut records = Vec::new();
        let mut locations = Vec::new();
        let mut settings_observations = Vec::new();
        for (index, raw_line) in input.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let line_number = index + 1;
            let parsed = serde_json::from_str::<PevcapJsonlLine>(line).map_err(|source| {
                PevcapJsonlError::Deserialize {
                    line: line_number,
                    source,
                }
            })?;
            if header.is_none() {
                let PevcapJsonlLine::Header { .. } = &parsed else {
                    return Err(PevcapJsonlError::MissingHeader);
                };
            }
            match parsed {
                PevcapJsonlLine::Header {
                    magic,
                    version: decoded_version,
                    header: decoded_header,
                } => {
                    if header.is_some() {
                        return Err(PevcapJsonlError::DuplicateHeader { line: line_number });
                    }
                    if magic != PEVCAP_MAGIC {
                        return Err(PevcapJsonlError::InvalidMagic { line: line_number });
                    }
                    if !decoded_version.is_supported() {
                        return Err(PevcapJsonlError::UnsupportedVersion {
                            line: line_number,
                            version: decoded_version,
                        });
                    }
                    version = Some(decoded_version);
                    header = Some(decoded_header.try_into_header()?);
                }
                PevcapJsonlLine::Record { record } => {
                    records.push(record.try_into_record().map_err(|source| {
                        PevcapJsonlError::Record {
                            line: line_number,
                            source,
                        }
                    })?);
                }
                PevcapJsonlLine::Location { location } => {
                    locations.push(location.into_raw_observation());
                }
                PevcapJsonlLine::SettingsObservation { observation } => {
                    observation
                        .validate()
                        .map_err(PevcapJsonlError::SettingsObservation)?;
                    ensure_settings_observation_count(
                        settings_observations.len().saturating_add(1),
                    )
                    .map_err(PevcapJsonlError::SettingsObservation)?;
                    settings_observations.push(observation);
                }
            }
        }
        Ok(Self {
            version: version.ok_or(PevcapJsonlError::MissingHeader)?,
            header: header.ok_or(PevcapJsonlError::MissingHeader)?,
            records,
            locations,
            settings_observations,
        })
    }

    /// Serializes this capture as a binary PEVCAP container.
    ///
    /// The container starts with PEVCAP magic and version bytes, followed by a
    /// length-prefixed header payload and ordered length-prefixed record
    /// payloads.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapBinaryError::Serialize`] when payload serialization
    /// fails, or [`PevcapBinaryError::LengthTooLarge`] when a payload cannot be
    /// represented by the v1 length prefix.
    #[cfg(feature = "serde")]
    pub fn to_binary(&self) -> Result<Vec<u8>, PevcapBinaryError> {
        if !self.version.is_supported() {
            return Err(PevcapBinaryError::UnsupportedVersion {
                version: self.version,
            });
        }
        ensure_settings_observation_count(self.settings_observations.len())
            .map_err(PevcapBinaryError::SettingsObservation)?;
        let header = serde_json::to_vec(&PevcapHeaderJson::from(&self.header))
            .map_err(PevcapBinaryError::Serialize)?;
        let mut output = Vec::new();
        output.extend_from_slice(&PEVCAP_MAGIC);
        write_u16_le(&mut output, self.version.major);
        write_u16_le(&mut output, self.version.minor);
        write_len_prefixed(&mut output, PevcapBinarySection::Header, &header)?;
        write_u32_le(
            &mut output,
            u32::try_from(self.records.len()).map_err(|_| PevcapBinaryError::LengthTooLarge {
                section: PevcapBinarySection::RecordCount,
                len: self.records.len(),
            })?,
        );
        for record in &self.records {
            let payload = serde_json::to_vec(&PevcapRecordJson::from(record))
                .map_err(PevcapBinaryError::Serialize)?;
            write_len_prefixed(&mut output, PevcapBinarySection::Record, &payload)?;
        }
        write_u32_le(
            &mut output,
            u32::try_from(self.locations.len()).map_err(|_| PevcapBinaryError::LengthTooLarge {
                section: PevcapBinarySection::LocationCount,
                len: self.locations.len(),
            })?,
        );
        for location in &self.locations {
            let payload = serde_json::to_vec(&PevcapLocationJson::from(location))
                .map_err(PevcapBinaryError::Serialize)?;
            write_len_prefixed(&mut output, PevcapBinarySection::Location, &payload)?;
        }
        write_binary_settings_observations(&mut output, &self.settings_observations)?;
        Ok(output)
    }

    /// Deserializes a capture from a binary PEVCAP container.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapBinaryError`] when the container is malformed, has the
    /// wrong magic/version, is truncated, has trailing bytes, or violates PEVCAP
    /// header bounds.
    #[cfg(feature = "serde")]
    pub fn from_binary(input: &[u8]) -> Result<Self, PevcapBinaryError> {
        let mut remaining = input;
        let magic = read_exact(
            &mut remaining,
            PEVCAP_MAGIC.len(),
            PevcapBinarySection::Magic,
        )?;
        if magic != PEVCAP_MAGIC {
            return Err(PevcapBinaryError::InvalidMagic);
        }
        let version = PevcapFormatVersion {
            major: read_u16_le(&mut remaining, PevcapBinarySection::Version)?,
            minor: read_u16_le(&mut remaining, PevcapBinarySection::Version)?,
        };
        if !version.is_supported() {
            return Err(PevcapBinaryError::UnsupportedVersion { version });
        }
        let header = read_len_prefixed(&mut remaining, PevcapBinarySection::Header)?;
        let header = serde_json::from_slice::<PevcapHeaderJson>(header)
            .map_err(|source| PevcapBinaryError::Deserialize {
                section: PevcapBinarySection::Header,
                source,
            })?
            .try_into_header()?;
        let record_count = read_u32_le(&mut remaining, PevcapBinarySection::RecordCount)?;
        ensure_count_framing(record_count, remaining.len(), PevcapBinarySection::Record)?;
        let mut records = Vec::with_capacity(record_count as usize);
        for _ in 0..record_count {
            let payload = read_len_prefixed(&mut remaining, PevcapBinarySection::Record)?;
            let record = serde_json::from_slice::<PevcapRecordJson>(payload).map_err(|source| {
                PevcapBinaryError::Deserialize {
                    section: PevcapBinarySection::Record,
                    source,
                }
            })?;
            records.push(
                record
                    .try_into_record()
                    .map_err(PevcapBinaryError::Record)?,
            );
        }
        let location_count = read_u32_le(&mut remaining, PevcapBinarySection::LocationCount)?;
        ensure_count_framing(
            location_count,
            remaining.len(),
            PevcapBinarySection::Location,
        )?;
        let mut locations = Vec::with_capacity(location_count as usize);
        for _ in 0..location_count {
            let payload = read_len_prefixed(&mut remaining, PevcapBinarySection::Location)?;
            let location = serde_json::from_slice::<PevcapLocationJson>(payload)
                .map_err(|source| PevcapBinaryError::Deserialize {
                    section: PevcapBinarySection::Location,
                    source,
                })?
                .into_raw_observation();
            locations.push(location);
        }
        let settings_observations = read_binary_settings_observations(&mut remaining)?;
        if !remaining.is_empty() {
            return Err(PevcapBinaryError::TrailingBytes {
                len: remaining.len(),
            });
        }
        Ok(Self {
            version,
            header,
            records,
            locations,
            settings_observations,
        })
    }

    /// Serializes this capture using the requested PEVCAP encoding.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapCodecError`] when the selected encoder cannot serialize
    /// the capture.
    #[cfg(feature = "serde")]
    pub fn encode(&self, encoding: PevcapEncoding) -> Result<Vec<u8>, PevcapCodecError> {
        match encoding {
            PevcapEncoding::Jsonl => Ok(self.to_jsonl()?.into_bytes()),
            PevcapEncoding::Binary => Ok(self.to_binary()?),
        }
    }

    /// Deserializes a capture using the requested PEVCAP encoding.
    ///
    /// # Errors
    ///
    /// Returns [`PevcapCodecError`] when the selected decoder cannot parse the
    /// input bytes.
    #[cfg(feature = "serde")]
    pub fn decode(input: &[u8], encoding: PevcapEncoding) -> Result<Self, PevcapCodecError> {
        match encoding {
            PevcapEncoding::Jsonl => Ok(Self::from_jsonl(std::str::from_utf8(input)?)?),
            PevcapEncoding::Binary => Ok(Self::from_binary(input)?),
        }
    }
}

/// Original-record boundary exposed to caller-owned replay context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PevcapReplayRecord<'a> {
    /// Before explicit link handling or notification chunking, after any synthetic link-up.
    Before(&'a PevcapRecord),
    /// After the complete record has been applied to the host, before the next record.
    After(&'a PevcapRecord),
}

/// Notification chunking mode used by PEVCAP replay.
#[derive(Clone, Copy, Debug)]
pub enum PevcapReplayMode<'a> {
    /// Replay each inbound notification as one payload.
    Whole,

    /// Replay each inbound notification one byte at a time.
    OneByte,

    /// Replay each inbound notification according to the supplied lengths.
    Lengths(&'a [NotificationChunkLen]),
}

/// Counts observed while replaying a PEVCAP stream.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PevcapReplayStats {
    /// Number of host inputs, including a synthetic `LinkUp` when required.
    pub replay_input_count: usize,

    /// Largest inbound notification payload observed.
    pub max_notification_len: usize,
}

impl PevcapReplayStats {
    /// Builds the deterministic arbitrary notification chunk plan used by
    /// replay equivalence checks.
    #[must_use]
    pub fn arbitrary_notification_chunk_lengths(&self) -> Vec<NotificationChunkLen> {
        let mut lengths = Vec::new();
        let mut covered = 0usize;
        for chunk_len in [2usize, 3, 5].into_iter().cycle() {
            if covered >= self.max_notification_len {
                break;
            }
            let remaining = self.max_notification_len - covered;
            let next = chunk_len.min(remaining);
            lengths.push(NotificationChunkLen::from_bytes(next));
            covered += next;
        }
        lengths
    }
}

/// Error returned when streaming replay fails while parsing or decoding
/// session output.
#[cfg(feature = "serde")]
#[derive(Debug, Error)]
pub enum PevcapReplayError {
    /// The source stream failed.
    #[error(transparent)]
    Stream(#[from] PevcapStreamError),

    /// The session exceeded its bounded output retention limit.
    #[error(transparent)]
    Output(#[from] SessionOutputError),
}

enum PevcapReplayStep<'a> {
    Drain,
    Notification(&'a PevcapRecord),
}

fn replay_pevcap_capture<S, E>(
    capture: &PevcapCapture,
    host: &mut HostSession<S>,
    mut record_context: impl FnMut(PevcapReplayRecord<'_>, &mut HostSession<S>),
    mut handle_step: impl FnMut(PevcapReplayStep<'_>, &mut HostSession<S>) -> Result<(), E>,
) -> Result<(), E>
where
    S: ProtocolSession,
{
    if !capture
        .records
        .iter()
        .any(|record| record.direction == PevcapDirection::LinkUp)
    {
        host.ingest_link_up(LinkInfo {
            monotonic_ms: MonotonicTimestamp::new(0),
            max_write_len: capture.header.write_limit,
        });
        handle_step(PevcapReplayStep::Drain, host)?;
    }

    for record in &capture.records {
        record_context(PevcapReplayRecord::Before(record), host);
        match record.direction {
            PevcapDirection::LinkUp => {
                host.ingest_link_up(LinkInfo {
                    monotonic_ms: record.monotonic_ms,
                    max_write_len: record.link_max_write_len,
                });
            }
            PevcapDirection::LinkDown => host.ingest_link_down(),
            PevcapDirection::Inbound => {
                handle_step(PevcapReplayStep::Notification(record), host)?;
            }
            PevcapDirection::Outbound => {}
        }
        record_context(PevcapReplayRecord::After(record), host);
        handle_step(PevcapReplayStep::Drain, host)?;
    }

    Ok(())
}

fn replay_pevcap_notification_chunks<E>(
    record: &PevcapRecord,
    mode: PevcapReplayMode<'_>,
    mut replay_chunk: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    match mode {
        PevcapReplayMode::Whole => replay_chunk(record.bytes.as_ref())?,
        PevcapReplayMode::OneByte => {
            for chunk in record.bytes.as_ref().chunks(1) {
                replay_chunk(chunk)?;
            }
        }
        PevcapReplayMode::Lengths(lengths) => {
            let mut offset = 0usize;
            for length in lengths.iter().copied().filter(|length| !length.is_whole()) {
                if offset >= record.bytes.len() {
                    break;
                }
                let end = offset
                    .saturating_add(length.as_bytes())
                    .min(record.bytes.len());
                replay_chunk(&record.bytes[offset..end])?;
                offset = end;
            }
            if offset < record.bytes.len() {
                replay_chunk(&record.bytes[offset..])?;
            }
        }
    }
    Ok(())
}

fn replay_pevcap_notification<S>(
    record: &PevcapRecord,
    mode: PevcapReplayMode<'_>,
    host: &mut HostSession<S>,
    outputs: &mut Vec<SessionOutput>,
) where
    S: ProtocolSession,
{
    let result: Result<(), Infallible> = replay_pevcap_notification_chunks(record, mode, |bytes| {
        host.ingest(SessionInput::Notification {
            channel: record.characteristic,
            service: None,
            bytes,
            monotonic_ms: record.monotonic_ms,
        });
        host.drain_outputs_into(outputs);
        Ok(())
    });
    match result {
        Ok(()) => {}
        Err(error) => match error {},
    }
}

fn replay_pevcap_notification_semantic_checked<S>(
    record: &PevcapRecord,
    mode: PevcapReplayMode<'_>,
    host: &mut HostSession<S>,
    outputs: &mut Vec<SessionOutput>,
    events: &mut Vec<DeviceEvent>,
    output_limit: crate::ParserQueuedOutputCount,
) -> Result<(), SessionOutputError>
where
    S: ProtocolSession,
{
    replay_pevcap_notification_chunks(record, mode, |bytes| {
        host.ingest(SessionInput::Notification {
            channel: record.characteristic,
            service: None,
            bytes,
            monotonic_ms: record.monotonic_ms,
        });
        drain_semantic_events_checked(host, outputs, events, output_limit)
    })
}

/// JSONL PEVCAP import/export error.
#[cfg(feature = "serde")]
#[derive(Debug, Error)]
pub enum PevcapJsonlError {
    /// User-reported settings violated structural evidence bounds.
    #[error("invalid capture settings observation: {0}")]
    SettingsObservation(CaptureSettingsObservationError),
    /// Reading the JSONL stream failed.
    #[error("failed to read PEVCAP JSONL: {0}")]
    Io(#[from] io::Error),

    /// JSON serialization failed.
    #[error("failed to serialize PEVCAP JSONL: {0}")]
    Serialize(serde_json::Error),

    /// JSON deserialization failed for a specific line.
    #[error("failed to deserialize PEVCAP JSONL line {line}: {source}")]
    Deserialize {
        /// One-based line number.
        line: usize,

        /// Underlying JSON error.
        source: serde_json::Error,
    },

    /// A JSONL line exceeded the bounded streaming buffer.
    #[error("PEVCAP JSONL line exceeds the {max}-byte limit")]
    LineTooLong {
        /// Maximum accepted line length.
        max: usize,
    },

    /// The JSONL stream did not start with a capture header.
    #[error("PEVCAP JSONL is missing a header line")]
    MissingHeader,

    /// More than one header line was encountered.
    #[error("duplicate PEVCAP JSONL header at line {line}")]
    DuplicateHeader {
        /// One-based line number.
        line: usize,
    },

    /// Header magic bytes did not match PEVCAP.
    #[error("invalid PEVCAP JSONL magic at line {line}")]
    InvalidMagic {
        /// One-based line number.
        line: usize,
    },

    /// Header version is not supported by this reader.
    #[error("unsupported PEVCAP JSONL version {version:?} at line {line}")]
    UnsupportedVersion {
        /// One-based line number.
        line: usize,

        /// Decoded version.
        version: PevcapFormatVersion,
    },

    /// Header metadata violated bounded PEVCAP limits.
    #[error(transparent)]
    Header(#[from] PevcapHeaderError),

    /// A record line decoded as JSON but violated PEVCAP record invariants.
    #[error("malformed PEVCAP JSONL record at line {line}: {source}")]
    Record {
        /// One-based line number.
        line: usize,

        /// Record invariant failure.
        source: PevcapRecordError,
    },

    /// A location line decoded as JSON but violated location invariants.
    #[error("malformed PEVCAP JSONL location at line {line}: {source}")]
    Location {
        /// One-based line number.
        line: usize,

        /// Location invariant failure.
        source: PevcapPhoneLocationError,
    },
}

/// PEVCAP encoding/decoding error for format-dispatched tooling.
#[cfg(feature = "serde")]
#[derive(Debug, Error)]
pub enum PevcapCodecError {
    /// JSONL text was not valid UTF-8.
    #[error("PEVCAP JSONL input is not valid UTF-8: {0}")]
    Utf8(#[from] std::str::Utf8Error),

    /// JSONL import or export failed.
    #[error(transparent)]
    Jsonl(#[from] PevcapJsonlError),

    /// Binary import or export failed.
    #[error(transparent)]
    Binary(#[from] PevcapBinaryError),
}

/// PEVCAP binary container import/export error.
#[cfg(feature = "serde")]
#[derive(Debug, Error)]
pub enum PevcapBinaryError {
    /// User-reported settings violated structural evidence bounds.
    #[error("invalid capture settings observation: {0}")]
    SettingsObservation(CaptureSettingsObservationError),
    /// Reading the binary stream failed.
    #[error("failed to read PEVCAP binary: {0}")]
    Io(#[from] io::Error),

    /// Payload serialization failed.
    #[error("failed to serialize PEVCAP binary payload: {0}")]
    Serialize(serde_json::Error),

    /// Payload deserialization failed.
    #[error("failed to deserialize PEVCAP binary {section:?} payload: {source}")]
    Deserialize {
        /// Container section being decoded.
        section: PevcapBinarySection,

        /// Underlying JSON payload error.
        source: serde_json::Error,
    },

    /// Header magic bytes did not match PEVCAP.
    #[error("invalid PEVCAP binary magic")]
    InvalidMagic,

    /// Header version is not supported by this reader.
    #[error("unsupported PEVCAP binary version {version:?}")]
    UnsupportedVersion {
        /// Decoded version.
        version: PevcapFormatVersion,
    },

    /// The container ended before a section could be read completely.
    #[error("truncated PEVCAP binary {section:?} section")]
    Truncated {
        /// Container section being decoded.
        section: PevcapBinarySection,
    },

    /// The container had bytes after the expected final record.
    #[error("PEVCAP binary has {len} trailing bytes")]
    TrailingBytes {
        /// Number of unexpected trailing bytes.
        len: usize,
    },

    /// A payload length cannot be represented by the v1 framing prefix.
    #[error("PEVCAP binary {section:?} payload length {len} is too large")]
    LengthTooLarge {
        /// Container section being encoded.
        section: PevcapBinarySection,

        /// Payload length.
        len: usize,
    },

    /// A streaming payload exceeded the bounded decoder buffer.
    #[error("PEVCAP binary {section:?} payload length {len} exceeds the {max}-byte limit")]
    PayloadTooLarge {
        /// Container section being decoded.
        section: PevcapBinarySection,

        /// Advertised payload length.
        len: usize,

        /// Maximum accepted payload length.
        max: usize,
    },

    /// Header metadata violated bounded PEVCAP limits.
    #[error(transparent)]
    Header(#[from] PevcapHeaderError),

    /// A record payload decoded as JSON but violated PEVCAP record invariants.
    #[error("malformed PEVCAP binary record payload: {0}")]
    Record(PevcapRecordError),

    /// A location payload violated location invariants.
    #[error("malformed PEVCAP binary location payload: {0}")]
    Location(PevcapPhoneLocationError),
}

/// PEVCAP binary container section identifier for error reporting.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PevcapBinarySection {
    /// Number of independent settings snapshots.
    SettingsObservationCount,
    /// Independent user-reported settings snapshot.
    SettingsObservation,
    /// Magic bytes at the start of the container.
    Magic,

    /// Format version fields.
    Version,

    /// Capture header payload.
    Header,

    /// Number of ordered records in the container.
    RecordCount,

    /// Number of independent location samples in the container.
    LocationCount,

    /// Capture record payload.
    Record,

    /// Independent location sample payload.
    Location,
}

/// PEVCAP record-level invariant failure after raw file decoding.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum PevcapRecordError {
    /// An inbound notification record did not carry the required service UUID.
    #[error("inbound PEVCAP record is missing service UUID")]
    MissingInboundService,

    /// A non-inbound record carried service metadata.
    #[error("non-inbound PEVCAP record carried service UUID")]
    UnexpectedService,

    /// An outbound write record did not carry the required write mode.
    #[error("outbound PEVCAP record is missing write mode")]
    MissingOutboundWriteMode,

    /// A non-outbound record carried write-mode metadata.
    #[error("non-outbound PEVCAP record carried write mode")]
    UnexpectedWriteMode,

    /// A non-link-up record carried link maximum write length metadata.
    #[error("non-link-up PEVCAP record carried link max write length")]
    UnexpectedLinkMaxWriteLen,

    /// A non-outbound record carried request-target metadata.
    #[error("non-outbound PEVCAP record carried request target metadata")]
    UnexpectedTarget,

    /// A non-outbound record carried native write receipt metadata.
    #[error("non-outbound PEVCAP record carried native write receipt metadata")]
    UnexpectedWriteReceipt,

    /// A diagnostic record contained the prohibited music field.
    #[error("music metadata is prohibited in PEVCAP records")]
    UnexpectedMusic,

    /// A link lifecycle record carried payload bytes.
    #[error("link lifecycle PEVCAP record carried payload bytes")]
    UnexpectedLinkBytes,
}

#[cfg(feature = "serde")]
fn write_u16_le(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

#[cfg(feature = "serde")]
fn write_u32_le(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

#[cfg(feature = "serde")]
fn write_len_prefixed(
    output: &mut Vec<u8>,
    section: PevcapBinarySection,
    payload: &[u8],
) -> Result<(), PevcapBinaryError> {
    write_u32_le(
        output,
        u32::try_from(payload.len()).map_err(|_| PevcapBinaryError::LengthTooLarge {
            section,
            len: payload.len(),
        })?,
    );
    output.extend_from_slice(payload);
    Ok(())
}

#[cfg(feature = "serde")]
fn read_exact<'input>(
    input: &mut &'input [u8],
    len: usize,
    section: PevcapBinarySection,
) -> Result<&'input [u8], PevcapBinaryError> {
    if input.len() < len {
        return Err(PevcapBinaryError::Truncated { section });
    }
    let (head, tail) = input.split_at(len);
    *input = tail;
    Ok(head)
}

#[cfg(feature = "serde")]
fn read_u16_le(input: &mut &[u8], section: PevcapBinarySection) -> Result<u16, PevcapBinaryError> {
    let bytes = read_exact(input, 2, section)?;
    let array =
        <[u8; 2]>::try_from(bytes).map_err(|_err| PevcapBinaryError::Truncated { section })?;
    Ok(u16::from_le_bytes(array))
}

#[cfg(feature = "serde")]
fn read_u32_le(input: &mut &[u8], section: PevcapBinarySection) -> Result<u32, PevcapBinaryError> {
    let bytes = read_exact(input, PEVCAP_BINARY_LENGTH_PREFIX_BYTES, section)?;
    let array = <[u8; PEVCAP_BINARY_LENGTH_PREFIX_BYTES]>::try_from(bytes)
        .map_err(|_err| PevcapBinaryError::Truncated { section })?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(feature = "serde")]
fn read_len_prefixed<'input>(
    input: &mut &'input [u8],
    section: PevcapBinarySection,
) -> Result<&'input [u8], PevcapBinaryError> {
    let len = read_u32_le(input, section)? as usize;
    read_exact(input, len, section)
}

#[cfg(feature = "serde")]
fn write_binary_settings_observations(
    output: &mut Vec<u8>,
    observations: &[CaptureSettingsObservation],
) -> Result<(), PevcapBinaryError> {
    write_u32_le(
        output,
        u32::try_from(observations.len()).map_err(|_| PevcapBinaryError::LengthTooLarge {
            section: PevcapBinarySection::SettingsObservationCount,
            len: observations.len(),
        })?,
    );
    for observation in observations {
        observation
            .validate()
            .map_err(PevcapBinaryError::SettingsObservation)?;
        let payload = serde_json::to_vec(observation).map_err(PevcapBinaryError::Serialize)?;
        write_len_prefixed(output, PevcapBinarySection::SettingsObservation, &payload)?;
    }
    Ok(())
}

#[cfg(feature = "serde")]
fn read_binary_settings_observations(
    remaining: &mut &[u8],
) -> Result<Vec<CaptureSettingsObservation>, PevcapBinaryError> {
    let mut observations = Vec::new();
    let count = read_u32_le(remaining, PevcapBinarySection::SettingsObservationCount)?;
    ensure_binary_settings_observation_count(count)?;
    ensure_count_framing(
        count,
        remaining.len(),
        PevcapBinarySection::SettingsObservation,
    )?;
    for _ in 0..count {
        let payload = read_len_prefixed(remaining, PevcapBinarySection::SettingsObservation)?;
        let observation =
            serde_json::from_slice::<CaptureSettingsObservation>(payload).map_err(|source| {
                PevcapBinaryError::Deserialize {
                    section: PevcapBinarySection::SettingsObservation,
                    source,
                }
            })?;
        observation
            .validate()
            .map_err(PevcapBinaryError::SettingsObservation)?;
        observations.push(observation);
    }
    Ok(observations)
}

#[cfg(feature = "serde")]
fn ensure_binary_settings_observation_count(count: u32) -> Result<(), PevcapBinaryError> {
    ensure_settings_observation_count(usize::try_from(count).unwrap_or(usize::MAX))
        .map_err(PevcapBinaryError::SettingsObservation)
}

#[cfg(feature = "serde")]
fn ensure_settings_observation_count(count: usize) -> Result<(), CaptureSettingsObservationError> {
    if count > MAX_CAPTURE_SETTINGS_OBSERVATIONS {
        return Err(CaptureSettingsObservationError::TooLarge);
    }
    Ok(())
}

#[cfg(feature = "serde")]
fn ensure_count_framing(
    count: u32,
    remaining_len: usize,
    section: PevcapBinarySection,
) -> Result<(), PevcapBinaryError> {
    if usize::try_from(count).unwrap_or(usize::MAX)
        > remaining_len / PEVCAP_BINARY_LENGTH_PREFIX_BYTES
    {
        return Err(PevcapBinaryError::Truncated { section });
    }
    Ok(())
}

#[cfg(feature = "serde")]
#[allow(clippy::large_enum_variant)]
#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PevcapJsonlLine {
    SettingsObservation {
        observation: CaptureSettingsObservation,
    },
    Header {
        magic: [u8; 8],
        version: PevcapFormatVersion,
        header: PevcapHeaderJson,
    },
    Record {
        record: PevcapRecordJson,
    },
    Location {
        location: PevcapLocationJson,
    },
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct PevcapHeaderJson {
    wall_clock_start_unix_ms: u64,
    platform_id: String,
    write_limit: Option<u16>,
    advertised_services: Vec<[u8; 16]>,
    gatt_fingerprints: Vec<GattFingerprintJson>,
    selected_session_key: Option<String>,
    resolved_identity: Option<PevcapResolvedIdentityJson>,
    #[serde(default)]
    resolver_evidence: Vec<String>,
    #[serde(default)]
    resolver_warnings: Vec<String>,
    library_version: String,
    registry_hash: [u8; 32],
    annotations: Vec<String>,
}

#[cfg(feature = "serde")]
impl From<&PevcapHeader> for PevcapHeaderJson {
    fn from(header: &PevcapHeader) -> Self {
        Self {
            wall_clock_start_unix_ms: header.wall_clock_start_unix_ms.as_milliseconds(),
            platform_id: header.platform_id.clone(),
            write_limit: header.write_limit.map(TransportWriteLimit::as_bytes),
            advertised_services: header
                .advertised_services
                .iter()
                .map(|channel| channel.as_bytes())
                .collect(),
            gatt_fingerprints: header
                .gatt_fingerprints
                .iter()
                .map(GattFingerprintJson::from)
                .collect(),
            selected_session_key: header.selected_session_key.clone(),
            resolved_identity: header
                .resolved_identity
                .as_ref()
                .map(PevcapResolvedIdentityJson::from),
            resolver_evidence: header.resolver_evidence.iter().cloned().collect(),
            resolver_warnings: header.resolver_warnings.iter().cloned().collect(),
            library_version: header.library_version.clone(),
            registry_hash: header.registry_hash,
            annotations: header.annotations.iter().cloned().collect(),
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapHeaderJson {
    fn try_into_header(self) -> Result<PevcapHeader, PevcapHeaderError> {
        let advertised_services = self
            .advertised_services
            .into_iter()
            .map(GattChannel::from_bytes)
            .collect::<Vec<_>>();
        let gatt_fingerprints = self
            .gatt_fingerprints
            .into_iter()
            .map(GattFingerprintJson::into_fingerprint)
            .collect::<Vec<_>>();
        let resolver_evidence = self
            .resolver_evidence
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let resolver_warnings = self
            .resolver_warnings
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let annotations = self
            .annotations
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();

        PevcapHeader::new(
            WallClockUnixTimestamp::from_milliseconds(self.wall_clock_start_unix_ms),
            self.platform_id,
            self.write_limit.map(TransportWriteLimit::from_bytes),
            &advertised_services,
            &gatt_fingerprints,
            self.selected_session_key.as_deref(),
            self.resolved_identity
                .map(PevcapResolvedIdentityJson::into_identity),
            self.library_version,
            self.registry_hash,
            &annotations,
        )?
        .with_resolver_context(&resolver_evidence, &resolver_warnings)
    }
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct PevcapResolvedIdentityJson {
    protocol_family: Option<ProtocolFamilyJson>,
    model: Option<VerifiedStringJson>,
    firmware: Option<VerifiedStringJson>,
}

#[cfg(feature = "serde")]
impl From<&PevcapResolvedIdentity> for PevcapResolvedIdentityJson {
    fn from(identity: &PevcapResolvedIdentity) -> Self {
        Self {
            protocol_family: identity.protocol_family.map(ProtocolFamilyJson::from),
            model: identity.model.as_ref().map(VerifiedStringJson::from),
            firmware: identity.firmware.as_ref().map(VerifiedStringJson::from),
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapResolvedIdentityJson {
    fn into_identity(self) -> PevcapResolvedIdentity {
        PevcapResolvedIdentity {
            protocol_family: self.protocol_family.map(ProtocolFamilyJson::into_family),
            model: self.model.map(VerifiedStringJson::into_verified_value),
            firmware: self.firmware.map(VerifiedStringJson::into_verified_value),
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct VerifiedStringJson {
    value: String,
    verification: VerificationStatusJson,
}

#[cfg(feature = "serde")]
impl From<&VerifiedValue<String>> for VerifiedStringJson {
    fn from(value: &VerifiedValue<String>) -> Self {
        Self {
            value: value.value.clone(),
            verification: VerificationStatusJson::from(value.verification),
        }
    }
}

#[cfg(feature = "serde")]
impl VerifiedStringJson {
    fn into_verified_value(self) -> VerifiedValue<String> {
        VerifiedValue {
            value: self.value,
            verification: self.verification.into_status(),
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy)]
struct ProtocolFamilyJson(ProtocolFamily);

#[cfg(feature = "serde")]
impl Serialize for ProtocolFamilyJson {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.canonical_name())
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for ProtocolFamilyJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        ProtocolFamily::parse_slug(&raw)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown protocol family: {raw}")))
    }
}

#[cfg(feature = "serde")]
impl From<ProtocolFamily> for ProtocolFamilyJson {
    fn from(family: ProtocolFamily) -> Self {
        Self(family)
    }
}

#[cfg(feature = "serde")]
impl ProtocolFamilyJson {
    const fn into_family(self) -> ProtocolFamily {
        self.0
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Deserialize, Serialize)]
enum VerificationStatusJson {
    Unverified,
    Inferred,
    SourceVerified,
    HardwareVerified,
    SourceAndHardwareVerified,
}

#[cfg(feature = "serde")]
impl From<VerificationStatus> for VerificationStatusJson {
    fn from(status: VerificationStatus) -> Self {
        match status {
            VerificationStatus::Unverified => Self::Unverified,
            VerificationStatus::Inferred => Self::Inferred,
            VerificationStatus::SourceVerified => Self::SourceVerified,
            VerificationStatus::HardwareVerified => Self::HardwareVerified,
            VerificationStatus::SourceAndHardwareVerified => Self::SourceAndHardwareVerified,
        }
    }
}

#[cfg(feature = "serde")]
impl VerificationStatusJson {
    const fn into_status(self) -> VerificationStatus {
        match self {
            Self::Unverified => VerificationStatus::Unverified,
            Self::Inferred => VerificationStatus::Inferred,
            Self::SourceVerified => VerificationStatus::SourceVerified,
            Self::HardwareVerified => VerificationStatus::HardwareVerified,
            Self::SourceAndHardwareVerified => VerificationStatus::SourceAndHardwareVerified,
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct GattFingerprintJson {
    service: [u8; 16],
    characteristic: [u8; 16],
    roles: GattRolesJson,
    verification: VerificationStatusJson,
}

#[cfg(feature = "serde")]
impl From<&GattFingerprint> for GattFingerprintJson {
    fn from(fingerprint: &GattFingerprint) -> Self {
        Self {
            service: fingerprint.service.as_bytes(),
            characteristic: fingerprint.characteristic.as_bytes(),
            roles: GattRolesJson::from(fingerprint.roles),
            verification: VerificationStatusJson::from(fingerprint.verification),
        }
    }
}

#[cfg(feature = "serde")]
impl GattFingerprintJson {
    fn into_fingerprint(self) -> GattFingerprint {
        GattFingerprint {
            service: GattChannel::from_bytes(self.service),
            characteristic: GattChannel::from_bytes(self.characteristic),
            roles: self.roles.into_roles(),
            verification: self.verification.into_status(),
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct GattRolesJson {
    roles: Vec<GattRoleJson>,
}

#[cfg(feature = "serde")]
impl From<GattRoles> for GattRolesJson {
    fn from(roles: GattRoles) -> Self {
        let mut serialized = Vec::with_capacity(5);
        if roles.supports_read() {
            serialized.push(GattRoleJson::Read);
        }
        if roles.supports_write() {
            serialized.push(GattRoleJson::Write);
        }
        if roles.supports_write_without_response() {
            serialized.push(GattRoleJson::WriteWithoutResponse);
        }
        if roles.supports_notify() {
            serialized.push(GattRoleJson::Notify);
        }
        if roles.supports_indicate() {
            serialized.push(GattRoleJson::Indicate);
        }
        Self { roles: serialized }
    }
}

#[cfg(feature = "serde")]
impl GattRolesJson {
    fn into_roles(self) -> GattRoles {
        self.roles
            .into_iter()
            .fold(GattRoles::empty(), |roles, role| role.apply(roles))
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Deserialize, Serialize)]
enum GattRoleJson {
    Read,
    Write,
    WriteWithoutResponse,
    Notify,
    Indicate,
}

#[cfg(feature = "serde")]
impl GattRoleJson {
    const fn apply(self, roles: GattRoles) -> GattRoles {
        match self {
            Self::Read => roles.with_read(),
            Self::Write => roles.with_write(),
            Self::WriteWithoutResponse => roles.with_write_without_response(),
            Self::Notify => roles.with_notify(),
            Self::Indicate => roles.with_indicate(),
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct PevcapRecordJson {
    monotonic_ms: u64,
    direction: PevcapDirectionJson,
    characteristic: [u8; 16],
    service: Option<[u8; 16]>,
    write_mode: Option<WriteModeJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link_max_write_len: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<PevcapRequestTargetJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    write_receipt: Option<PevcapWriteReceipt>,
    bytes: Bytes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    telemetry: Option<RawTelemetryReadback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    semantic_telemetry: Option<PevcapSemanticTelemetryJson>,
    #[serde(
        default,
        rename = "music",
        skip_serializing,
        deserialize_with = "music_field_present"
    )]
    music_present: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phone_location: Option<PevcapPhoneLocation>,
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct PevcapSemanticTelemetryJson {
    observed_at_ms: Option<u64>,
    provenance: PevcapTelemetryProvenance,
    snapshot_schema_version: u16,
    library_version: String,
    snapshot_json: String,
}

#[cfg(feature = "serde")]
impl From<&PevcapSemanticTelemetry> for PevcapSemanticTelemetryJson {
    fn from(telemetry: &PevcapSemanticTelemetry) -> Self {
        Self {
            observed_at_ms: telemetry.observed_at_ms.map(MonotonicTimestamp::get),
            provenance: telemetry.provenance,
            snapshot_schema_version: telemetry.snapshot_schema_version,
            library_version: telemetry.library_version.clone(),
            snapshot_json: telemetry.snapshot_json.clone(),
        }
    }
}

#[cfg(feature = "serde")]
impl From<PevcapSemanticTelemetryJson> for PevcapSemanticTelemetry {
    fn from(telemetry: PevcapSemanticTelemetryJson) -> Self {
        Self {
            observed_at_ms: telemetry.observed_at_ms.map(MonotonicTimestamp::new),
            provenance: telemetry.provenance,
            snapshot_schema_version: telemetry.snapshot_schema_version,
            library_version: telemetry.library_version,
            snapshot_json: telemetry.snapshot_json,
        }
    }
}

#[cfg(feature = "serde")]
fn music_field_present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(deserializer)?;
    Ok(true)
}

#[cfg(feature = "serde")]
#[derive(Deserialize, Serialize)]
struct PevcapLocationJson {
    receipt_monotonic_ms: u64,
    location: PevcapPhoneLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_monotonic_offset_ms: Option<i64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "serde_optional_float_bits"
    )]
    source_timestamp_unix_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    simulated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    produced_by_accessory: Option<bool>,
}

#[cfg(feature = "serde")]
impl From<&PevcapLocationSample> for PevcapLocationJson {
    fn from(sample: &PevcapLocationSample) -> Self {
        Self {
            receipt_monotonic_ms: sample.receipt_monotonic_ms.as_milliseconds(),
            location: sample.location,
            source_monotonic_offset_ms: sample.source_monotonic_offset_ms,
            source_timestamp_unix_seconds: sample.source_timestamp_unix_seconds,
            simulated: sample.simulated,
            produced_by_accessory: sample.produced_by_accessory,
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapLocationJson {
    fn try_into_location(mut self) -> Result<PevcapLocationSample, PevcapPhoneLocationError> {
        if let Some(timestamp) = self.source_timestamp_unix_seconds {
            self.location.wall_clock_unix_ms =
                unix_milliseconds_from_seconds(timestamp).unwrap_or_default();
        }
        self.location.canonical()?;
        Ok(self.into_raw_observation())
    }

    fn into_raw_observation(self) -> PevcapLocationSample {
        PevcapLocationSample::from_raw_observation(
            MonotonicTimestamp::new(self.receipt_monotonic_ms),
            self.location,
            self.simulated,
            self.produced_by_accessory,
        )
        .with_source_monotonic_offset_ms(self.source_monotonic_offset_ms)
        .with_source_timestamp_unix_seconds(self.source_timestamp_unix_seconds)
    }
}

#[cfg(feature = "serde")]
impl From<&PevcapRecord> for PevcapRecordJson {
    fn from(record: &PevcapRecord) -> Self {
        Self {
            monotonic_ms: record.monotonic_ms.get(),
            direction: PevcapDirectionJson::from(record.direction),
            characteristic: record.characteristic.as_bytes(),
            service: record.service.map(GattChannel::as_bytes),
            write_mode: record.write_mode.map(WriteModeJson::from),
            link_max_write_len: record.link_max_write_len.map(TransportWriteLimit::as_bytes),
            target: record.target.map(PevcapRequestTargetJson::from),
            write_receipt: record.write_receipt,
            bytes: record.bytes.clone(),
            telemetry: record.telemetry.clone(),
            semantic_telemetry: record
                .semantic_telemetry
                .as_ref()
                .map(PevcapSemanticTelemetryJson::from),
            music_present: false,
            phone_location: record.phone_location,
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapRecordJson {
    fn try_into_record(self) -> Result<PevcapRecord, PevcapRecordError> {
        self.validate()?;
        Ok(PevcapRecord {
            monotonic_ms: MonotonicTimestamp::new(self.monotonic_ms),
            direction: self.direction.into_direction(),
            characteristic: GattChannel::from_bytes(self.characteristic),
            service: self.service.map(GattChannel::from_bytes),
            write_mode: self.write_mode.map(WriteModeJson::into_mode),
            link_max_write_len: self.link_max_write_len.map(TransportWriteLimit::from_bytes),
            target: self.target.map(PevcapRequestTargetJson::into_target),
            write_receipt: self.write_receipt,
            bytes: self.bytes,
            telemetry: self.telemetry,
            semantic_telemetry: self.semantic_telemetry.map(Into::into),
            phone_location: self.phone_location,
        })
    }

    fn validate(&self) -> Result<(), PevcapRecordError> {
        if self.music_present {
            return Err(PevcapRecordError::UnexpectedMusic);
        }
        if self.write_receipt.is_some()
            && !(match self.direction {
                PevcapDirectionJson::Outbound => true,
                _ => false,
            })
        {
            return Err(PevcapRecordError::UnexpectedWriteReceipt);
        }
        match self.direction {
            PevcapDirectionJson::LinkUp | PevcapDirectionJson::LinkDown => {
                if self.service.is_some() {
                    return Err(PevcapRecordError::UnexpectedService);
                }
                if self.write_mode.is_some() {
                    return Err(PevcapRecordError::UnexpectedWriteMode);
                }
                if self.target.is_some() {
                    return Err(PevcapRecordError::UnexpectedTarget);
                }
                if !self.bytes.is_empty() {
                    return Err(PevcapRecordError::UnexpectedLinkBytes);
                }
                if (match self.direction {
                    PevcapDirectionJson::LinkDown => true,
                    _ => false,
                }) && self.link_max_write_len.is_some()
                {
                    return Err(PevcapRecordError::UnexpectedLinkMaxWriteLen);
                }
            }
            PevcapDirectionJson::Inbound => {
                if self.service.is_none() {
                    return Err(PevcapRecordError::MissingInboundService);
                }
                if self.write_mode.is_some() {
                    return Err(PevcapRecordError::UnexpectedWriteMode);
                }
                if self.link_max_write_len.is_some() {
                    return Err(PevcapRecordError::UnexpectedLinkMaxWriteLen);
                }
                if self.target.is_some() {
                    return Err(PevcapRecordError::UnexpectedTarget);
                }
            }
            PevcapDirectionJson::Outbound => {
                if self.service.is_some() {
                    return Err(PevcapRecordError::UnexpectedService);
                }
                if self.write_mode.is_none() {
                    return Err(PevcapRecordError::MissingOutboundWriteMode);
                }
                if self.link_max_write_len.is_some() {
                    return Err(PevcapRecordError::UnexpectedLinkMaxWriteLen);
                }
            }
        }
        Ok(())
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PevcapRequestTargetJson {
    Local,
    VescCanController { controller_id: u8 },
}

#[cfg(feature = "serde")]
impl From<RequestTarget> for PevcapRequestTargetJson {
    fn from(target: RequestTarget) -> Self {
        match target {
            RequestTarget::Local => Self::Local,
            RequestTarget::VescCanController { controller_id } => Self::VescCanController {
                controller_id: controller_id.get(),
            },
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapRequestTargetJson {
    const fn into_target(self) -> RequestTarget {
        match self {
            Self::Local => RequestTarget::Local,
            Self::VescCanController { controller_id } => RequestTarget::VescCanController {
                controller_id: VescControllerId::new(controller_id),
            },
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Deserialize, Serialize)]
enum PevcapDirectionJson {
    LinkUp,
    LinkDown,
    Inbound,
    Outbound,
}

#[cfg(feature = "serde")]
impl From<PevcapDirection> for PevcapDirectionJson {
    fn from(direction: PevcapDirection) -> Self {
        match direction {
            PevcapDirection::LinkUp => Self::LinkUp,
            PevcapDirection::LinkDown => Self::LinkDown,
            PevcapDirection::Inbound => Self::Inbound,
            PevcapDirection::Outbound => Self::Outbound,
        }
    }
}

#[cfg(feature = "serde")]
impl PevcapDirectionJson {
    const fn into_direction(self) -> PevcapDirection {
        match self {
            Self::LinkUp => PevcapDirection::LinkUp,
            Self::LinkDown => PevcapDirection::LinkDown,
            Self::Inbound => PevcapDirection::Inbound,
            Self::Outbound => PevcapDirection::Outbound,
        }
    }
}

#[cfg(feature = "serde")]
#[derive(Clone, Copy, Deserialize, Serialize)]
enum WriteModeJson {
    WithResponse,
    WithoutResponse,
}

#[cfg(feature = "serde")]
impl From<WriteMode> for WriteModeJson {
    fn from(mode: WriteMode) -> Self {
        match mode {
            WriteMode::WithResponse => Self::WithResponse,
            WriteMode::WithoutResponse => Self::WithoutResponse,
        }
    }
}

#[cfg(feature = "serde")]
impl WriteModeJson {
    const fn into_mode(self) -> WriteMode {
        match self {
            Self::WithResponse => WriteMode::WithResponse,
            Self::WithoutResponse => WriteMode::WithoutResponse,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NotificationByteLen, VerificationStatus};
    use proptest::prelude::*;
    #[cfg(feature = "serde")]
    use std::io::Cursor;
    use std::{cell::RefCell, rc::Rc};

    const fn ms(value: u64) -> MonotonicTimestamp {
        MonotonicTimestamp::new(value)
    }

    const fn wc(value: u64) -> WallClockUnixTimestamp {
        WallClockUnixTimestamp::new(value)
    }

    #[test]
    fn location_source_time_calibration_preserves_batches_across_callback_anchors() {
        let capture_started_at = ms(100);
        let first_callback_wall_clock = 1_700_000_000_010;
        let first_callback_monotonic = ms(120);

        assert_eq!(
            calibrate_location_source_offset_ms(
                capture_started_at,
                first_callback_monotonic,
                first_callback_wall_clock,
                1_700_000_000_008,
            ),
            Some(18)
        );
        assert_eq!(
            calibrate_location_source_offset_ms(
                capture_started_at,
                first_callback_monotonic,
                first_callback_wall_clock,
                1_700_000_000_009,
            ),
            Some(19)
        );
        assert_eq!(
            calibrate_location_source_offset_ms(
                capture_started_at,
                ms(130),
                1_700_000_000_013,
                1_700_000_000_010,
            ),
            Some(27)
        );
    }

    #[test]
    fn location_source_time_calibration_keeps_negative_offsets_and_rejects_overflow() {
        assert_eq!(
            calibrate_location_source_offset_ms(ms(200), ms(220), 1_000, 950),
            Some(-30)
        );
        assert_eq!(
            calibrate_location_source_offset_ms(ms(0), ms(u64::MAX), 0, u64::MAX),
            None
        );
    }

    #[test]
    fn source_timestamp_seconds_convert_to_checked_unix_milliseconds() {
        assert_eq!(
            unix_milliseconds_from_seconds(1_700_000_000.123_9),
            Some(1_700_000_000_123)
        );
        assert_eq!(unix_milliseconds_from_seconds(0.000_9), None);
        assert_eq!(unix_milliseconds_from_seconds(0.001_9), Some(1));
        assert_eq!(unix_milliseconds_from_seconds(0.0), None);
        assert_eq!(unix_milliseconds_from_seconds(-1.0), None);
        assert_eq!(unix_milliseconds_from_seconds(f64::NAN), None);
        assert_eq!(unix_milliseconds_from_seconds(f64::INFINITY), None);
        assert_eq!(unix_milliseconds_from_seconds(f64::MAX), None);
    }

    const fn write_len(value: u16) -> TransportWriteLimit {
        TransportWriteLimit::from_bytes(value)
    }

    #[derive(Clone, Default)]
    struct RecordingSession {
        bytes: Rc<RefCell<Vec<u8>>>,
        record_context: usize,
        input_contexts: Rc<RefCell<Vec<(PevcapDirection, usize)>>>,
    }

    impl ProtocolSession for RecordingSession {
        fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
            let direction = match &input {
                SessionInput::LinkUp(_) => Some(PevcapDirection::LinkUp),
                SessionInput::LinkDown => Some(PevcapDirection::LinkDown),
                SessionInput::Notification { .. } => Some(PevcapDirection::Inbound),
                SessionInput::Tick { .. } | SessionInput::Command(_) => None,
            };
            if let Some(direction) = direction {
                self.input_contexts
                    .borrow_mut()
                    .push((direction, self.record_context));
            }
            match input {
                SessionInput::LinkUp(link) => {
                    output.push(SessionOutput::Event(DeviceEvent::LinkUp(link)));
                }
                SessionInput::LinkDown => output.push(SessionOutput::Event(DeviceEvent::LinkDown)),
                SessionInput::Notification {
                    service: _,
                    channel,
                    bytes,
                    monotonic_ms,
                } => {
                    self.bytes.borrow_mut().extend_from_slice(bytes);
                    output.push(SessionOutput::NotificationIngest(
                        crate::NotificationIngestOutcome::ignored_wrong_channel(
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                        ),
                    ));
                }
                SessionInput::Tick { monotonic_ms } => {
                    output.push(SessionOutput::Event(DeviceEvent::Tick { monotonic_ms }));
                }
                SessionInput::Command(_) => {}
            }
        }
    }

    fn replay_outputs(capture: &PevcapCapture, mode: PevcapReplayMode<'_>) -> Vec<SessionOutput> {
        let recorder = RecordingSession::default();
        let mut host = HostSession::new(recorder);
        let mut outputs = Vec::new();
        capture.replay_mode_into_host(mode, &mut host, &mut outputs);
        outputs
    }

    fn replayed_bytes(capture: &PevcapCapture, mode: PevcapReplayMode<'_>) -> Vec<u8> {
        let recorder = RecordingSession::default();
        let bytes = Rc::clone(&recorder.bytes);
        let mut host = HostSession::new(recorder);
        let mut outputs = Vec::new();
        capture.replay_mode_into_host(mode, &mut host, &mut outputs);
        bytes.borrow().clone()
    }

    #[cfg(feature = "serde")]
    #[test]
    fn record_context_replay_runs_once_before_original_records_and_notification_chunks() {
        let channel = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .unwrap();
        let lengths = [NotificationChunkLen::from_bytes(2)];
        for explicit_link in [false, true] {
            let mut records = vec![PevcapRecord::outbound_write(
                ms(1),
                channel,
                WriteMode::WithoutResponse,
                Bytes::from_static(b"audit"),
            )];
            if explicit_link {
                records.push(PevcapRecord::link_up(ms(2), None));
            }
            records.push(PevcapRecord::inbound_notification(
                ms(3),
                channel,
                channel,
                Bytes::from_static(b"abc"),
            ));
            records.push(PevcapRecord::link_down(ms(4)));
            let capture = PevcapCapture::new(header.clone(), records);
            for mode in [
                PevcapReplayMode::Whole,
                PevcapReplayMode::OneByte,
                PevcapReplayMode::Lengths(&lengths),
            ] {
                assert_record_context_replay(&capture, mode, explicit_link);
            }
        }
    }

    #[cfg(feature = "serde")]
    #[derive(Default)]
    struct RecordContextLog {
        started: Vec<PevcapDirection>,
        completed: Vec<PevcapDirection>,
        expected_bytes: usize,
    }

    #[cfg(feature = "serde")]
    fn install_record_context(
        phase: PevcapReplayRecord<'_>,
        host: &mut HostSession<RecordingSession>,
        seen: &mut RecordContextLog,
    ) {
        match phase {
            PevcapReplayRecord::Before(record) => {
                assert_eq!(
                    seen.completed, seen.started,
                    "prior record must finish first"
                );
                seen.started.push(record.direction);
                if record.direction == PevcapDirection::Inbound {
                    seen.expected_bytes += record.bytes.len();
                }
                host.protocol_session_mut().record_context = seen.started.len();
            }
            PevcapReplayRecord::After(record) => {
                assert_eq!(
                    host.protocol_session().bytes.borrow().len(),
                    seen.expected_bytes
                );
                seen.completed.push(record.direction);
                host.protocol_session_mut().record_context = 0;
            }
        }
    }

    #[cfg(feature = "serde")]
    fn assert_record_context_replay(
        capture: &PevcapCapture,
        mode: PevcapReplayMode<'_>,
        contains_link_up: bool,
    ) {
        let recorder = RecordingSession::default();
        let observed = Rc::clone(&recorder.input_contexts);
        let mut host = HostSession::new(recorder);
        let mut outputs = Vec::new();
        let mut seen = RecordContextLog::default();
        capture.replay_with_record_context(mode, &mut host, &mut outputs, |record, host| {
            install_record_context(record, host, &mut seen);
        });
        let expected_records: Vec<_> = capture
            .records
            .iter()
            .map(|record| record.direction)
            .collect();
        assert_eq!(seen.started, expected_records);
        assert_eq!(seen.completed, expected_records);
        assert_eq!(outputs, replay_outputs(capture, mode));
        let contexts = observed.borrow().clone();
        if !contains_link_up {
            assert_eq!(contexts[0], (PevcapDirection::LinkUp, 0));
        }
        for (direction, context) in &contexts {
            if *context != 0 {
                assert_eq!(*direction, expected_records[context - 1]);
            }
        }
        assert!(
            contexts
                .iter()
                .filter(|(direction, _)| *direction == PevcapDirection::Inbound)
                .all(|(_, context)| *context
                    == expected_records
                        .iter()
                        .position(|direction| *direction == PevcapDirection::Inbound)
                        .unwrap()
                        + 1)
        );

        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture.encode(encoding).unwrap();
            let mut reader = PevcapReader::new(Cursor::new(bytes.clone()), encoding).unwrap();
            let recorder = RecordingSession::default();
            let observed = Rc::clone(&recorder.input_contexts);
            let mut host = HostSession::new(recorder);
            let mut streamed_outputs = Vec::new();
            let mut streamed_seen = RecordContextLog::default();
            let stats = reader
                .replay_into_host_with_record_context(
                    mode,
                    &mut host,
                    &mut streamed_outputs,
                    contains_link_up,
                    |record, host| install_record_context(record, host, &mut streamed_seen),
                )
                .unwrap();
            assert_eq!(streamed_seen.started, expected_records);
            assert_eq!(streamed_seen.completed, expected_records);
            assert_eq!(*observed.borrow(), contexts);
            assert_eq!(streamed_outputs, outputs);
            assert_eq!(stats.replay_input_count, capture.replay_input_count());

            let mut reader = PevcapReader::new(Cursor::new(bytes), encoding).unwrap();
            let recorder = RecordingSession::default();
            let observed = Rc::clone(&recorder.input_contexts);
            let mut semantic_seen = RecordContextLog::default();
            let (events, semantic_stats) = reader
                .replay_semantic_events_with_record_context(
                    mode,
                    recorder,
                    contains_link_up,
                    |record, host| install_record_context(record, host, &mut semantic_seen),
                )
                .unwrap();
            let expected_events: Vec<_> = outputs
                .iter()
                .filter_map(|output| match output {
                    SessionOutput::Event(event) => Some(event.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(semantic_seen.started, expected_records);
            assert_eq!(semantic_seen.completed, expected_records);
            assert_eq!(*observed.borrow(), contexts);
            assert_eq!(events, expected_events);
            assert_eq!(semantic_stats, stats);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn independent_location_samples_round_trip_without_becoming_transport_records() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let location = PevcapLocationSample::new(
            ms(2),
            PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_002,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: Some(3.0),
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            Some(true),
            Some(false),
        )
        .expect("location should validate");
        let capture = PevcapCapture::new_with_locations(header, vec![], vec![location]);

        let jsonl = capture.to_jsonl().expect("location JSONL should encode");
        let decoded_jsonl = PevcapCapture::from_jsonl(&jsonl).expect("location JSONL decodes");
        assert_eq!(decoded_jsonl.locations, capture.locations);
        assert_eq!(decoded_jsonl.records.len(), 0);
        let binary = capture.to_binary().expect("location binary should encode");
        let decoded_binary = PevcapCapture::from_binary(&binary).expect("location binary decodes");
        assert_eq!(decoded_binary.locations, capture.locations);
        assert_eq!(decoded_binary.replay_input_count(), 1);
    }

    #[test]
    fn pevcap_current_version_and_magic_are_stable() {
        assert_eq!(PEVCAP_MAGIC, *b"PEVCAP\0\0");
        assert_eq!(
            PevcapFormatVersion::current(),
            PevcapFormatVersion { major: 1, minor: 5 }
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_preserves_old_signed_and_new_directional_current_without_reinterpretation() {
        for (version, json) in [
            (
                1,
                r#"{"battery_current":{"value":{"value":-2000},"source":"reported"}}"#,
            ),
            (
                2,
                r#"{"battery_current":{"value":{"unknown":{"milliamps":2000}},"source":"reported"}}"#,
            ),
        ] {
            let mut capture = sample_pevcap_capture();
            let bytes = capture.records[1].bytes.clone();
            capture.records[1].semantic_telemetry = Some(PevcapSemanticTelemetry {
                observed_at_ms: Some(ms(8)),
                provenance: PevcapTelemetryProvenance::LiveSession,
                snapshot_schema_version: version,
                library_version: "test-build".to_owned(),
                snapshot_json: json.to_owned(),
            });
            let decoded = PevcapCapture::from_jsonl(&capture.to_jsonl().unwrap()).unwrap();
            assert_eq!(decoded.records[1].bytes, bytes);
            assert_eq!(
                decoded.records[1].semantic_telemetry,
                capture.records[1].semantic_telemetry
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_semantic_telemetry_round_trips_with_its_own_observation_time() {
        let mut capture = sample_pevcap_capture();
        capture.records[1] =
            capture.records[1]
                .clone()
                .with_semantic_telemetry(PevcapSemanticTelemetry {
                    observed_at_ms: Some(ms(8)),
                    provenance: PevcapTelemetryProvenance::LiveSession,
                    snapshot_schema_version: 1,
                    library_version: "test-build".to_owned(),
                    snapshot_json: r#"{"speed":{"value":1234,"unit":"millimeters_per_second"}}"#
                        .to_owned(),
                });

        let encoded = capture.to_jsonl().expect("capture serializes");
        let decoded = PevcapCapture::from_jsonl(&encoded).expect("capture decodes");

        assert_eq!(decoded, capture);
        assert_eq!(decoded.records[1].monotonic_ms, ms(9));
        assert_eq!(
            decoded.records[1]
                .semantic_telemetry
                .as_ref()
                .expect("semantic snapshot is retained")
                .observed_at_ms,
            Some(ms(8))
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_reader_replays_jsonl_one_record_at_a_time() {
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::link_up(ms(1), None),
                PevcapRecord::outbound_write(
                    ms(2),
                    characteristic,
                    WriteMode::WithoutResponse,
                    Bytes::from_static(b"N"),
                ),
            ],
        );
        let input = capture.to_jsonl().expect("capture should encode");
        let mut reader = PevcapReader::new(Cursor::new(input.into_bytes()), PevcapEncoding::Jsonl)
            .expect("streaming JSONL reader should validate the header");
        assert_eq!(reader.header(), &capture.header);
        let mut records = Vec::new();
        while let Some(record) = reader.next_record().expect("record should decode") {
            records.push(record);
        }
        assert_eq!(records, capture.records);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_reader_replays_binary_one_record_at_a_time() {
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![PevcapRecord::inbound_notification(
                ms(2),
                characteristic,
                characteristic,
                Bytes::from_static(b"telemetry"),
            )],
        );
        let input = capture
            .encode(PevcapEncoding::Binary)
            .expect("capture should encode");
        let mut reader = PevcapReader::new(Cursor::new(input), PevcapEncoding::Binary)
            .expect("streaming binary reader should validate the header");
        assert_eq!(reader.header(), &capture.header);
        assert_eq!(
            reader.next_record().expect("record should decode"),
            Some(capture.records[0].clone())
        );
        assert_eq!(reader.next_record().expect("stream should finish"), None);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_record_reader_drains_binary_locations_and_checks_eof() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let location = PevcapLocationSample::new(
            ms(3),
            PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_003,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            None,
            None,
        )
        .expect("location should validate");
        let capture = PevcapCapture::new_with_locations(header, vec![], vec![location]);
        let mut reader = PevcapReader::new(
            Cursor::new(capture.to_binary().expect("capture should encode")),
            PevcapEncoding::Binary,
        )
        .expect("streaming reader should validate the header");
        assert_eq!(reader.next_record().expect("records should drain"), None);
        assert_eq!(reader.next_record().expect("stream should finish"), None);

        let mut bytes = capture.to_binary().expect("capture should encode");
        bytes.push(0xaa);
        let mut reader = PevcapReader::new(Cursor::new(bytes), PevcapEncoding::Binary)
            .expect("streaming reader should validate the header");
        assert!(matches!(
            reader.next_record(),
            Err(PevcapStreamError::Binary(
                PevcapBinaryError::TrailingBytes { len: 1 }
            ))
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_reader_exposes_locations_after_transport_records() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let location = PevcapLocationSample::new(
            ms(3),
            PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_003,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            None,
            None,
        )
        .expect("location should validate");
        let capture = PevcapCapture::new_with_locations(
            header,
            vec![PevcapRecord::link_up(ms(1), None)],
            vec![location],
        );

        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let input = capture.encode(encoding).expect("capture should encode");
            let mut reader = PevcapReader::new(Cursor::new(input), encoding)
                .expect("streaming reader should validate the header");
            assert_eq!(
                reader.next_event().expect("record should decode"),
                Some(PevcapEvent::Record(capture.records[0].clone()))
            );
            assert_eq!(
                reader.next_event().expect("location should decode"),
                Some(PevcapEvent::Location(location))
            );
            assert_eq!(reader.next_event().expect("stream should finish"), None);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_binary_location_reader_skips_invalid_samples() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let location = PevcapLocationSample::new(
            ms(3),
            PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_003,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            None,
            None,
        )
        .expect("location should validate");
        let capture = PevcapCapture::new_with_locations(header, vec![], vec![location]);
        let mut bytes = capture.to_binary().expect("capture should encode");
        let latitude = b"39.7";
        let offset = bytes
            .windows(latitude.len())
            .position(|window| window == latitude)
            .expect("encoded latitude should be present");
        bytes[offset..offset + latitude.len()].copy_from_slice(b"91.0");

        let mut reader = PevcapReader::new(Cursor::new(bytes), PevcapEncoding::Binary)
            .expect("streaming reader should validate the header");
        assert_eq!(
            reader
                .next_location()
                .expect("invalid location should be skipped"),
            None
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_reader_preserves_jsonl_transport_location_interleaving() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let record = PevcapRecord::link_up(ms(1), None);
        let location = PevcapLocationSample::new(
            ms(2),
            PevcapPhoneLocation {
                wall_clock_unix_ms: 1_700_000_000_002,
                latitude_degrees: 39.7,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            None,
            None,
        )
        .expect("location should validate");
        let input = format!(
            "{}\n{}\n{}\n",
            header.to_jsonl_line().expect("header should encode"),
            location.to_jsonl_line().expect("location should encode"),
            record.to_jsonl_line().expect("record should encode")
        );
        let mut reader = PevcapReader::new(Cursor::new(input.into_bytes()), PevcapEncoding::Jsonl)
            .expect("reader should validate the header");
        assert_eq!(
            reader.next_event().expect("location should decode"),
            Some(PevcapEvent::Location(location))
        );
        assert_eq!(
            reader.next_event().expect("record should decode"),
            Some(PevcapEvent::Record(record))
        );
        assert_eq!(reader.next_event().expect("stream should finish"), None);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_reader_surfaces_location_rejection_reason_without_stopping() {
        let capture = sample_pevcap_capture();
        let invalid_location = PevcapLocationJson {
            receipt_monotonic_ms: 11,
            source_monotonic_offset_ms: None,
            source_timestamp_unix_seconds: None,
            location: PevcapPhoneLocation {
                wall_clock_unix_ms: 1_725_000_123_467,
                latitude_degrees: 91.0,
                longitude_degrees: -104.9,
                altitude_meters: 1_600.0,
                horizontal_accuracy_meters: Some(2.0),
                vertical_accuracy_meters: None,
                speed_meters_per_second: None,
                speed_accuracy_meters_per_second: None,
                course_degrees: Some(0.0),
                course_accuracy_degrees: None,
            },
            simulated: None,
            produced_by_accessory: None,
        };
        let rejected_observation = PevcapLocationSample::from_raw_observation(
            ms(11),
            invalid_location.location,
            invalid_location.simulated,
            invalid_location.produced_by_accessory,
        );
        let input = format!(
            "{}\n{}\n",
            capture
                .header
                .to_jsonl_line()
                .expect("header should encode"),
            serde_json::to_string(&PevcapJsonlLine::Location {
                location: invalid_location,
            })
            .expect("location should encode")
        );
        let mut reader = PevcapReader::new(Cursor::new(input.into_bytes()), PevcapEncoding::Jsonl)
            .expect("reader should validate the header");

        assert_eq!(
            reader.next_event().expect("rejection should be observable"),
            Some(PevcapEvent::LocationRejected(PevcapLocationRejection {
                observation: rejected_observation,
                reason: PevcapPhoneLocationError::InvalidLatitude,
            }))
        );
        assert_eq!(reader.next_event().expect("stream should finish"), None);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn owned_capture_round_trips_invalid_location_float_bits_in_both_encodings() {
        let mut capture = sample_pevcap_capture();
        let latitude = f64::from_bits(0x7ff8_0000_0000_0042);
        let speed = f64::NEG_INFINITY;
        let source_timestamp = f64::from_bits(0x7ff8_0000_0000_0077);
        capture.locations.push(
            PevcapLocationSample::from_raw_observation(
                ms(11),
                PevcapPhoneLocation {
                    wall_clock_unix_ms: 1_725_000_123_467,
                    latitude_degrees: latitude,
                    longitude_degrees: -104.9,
                    altitude_meters: 1_600.0,
                    horizontal_accuracy_meters: Some(-1.0),
                    vertical_accuracy_meters: None,
                    speed_meters_per_second: Some(speed),
                    speed_accuracy_meters_per_second: None,
                    course_degrees: Some(0.0),
                    course_accuracy_degrees: None,
                },
                Some(false),
                Some(true),
            )
            .with_source_timestamp_unix_seconds(Some(source_timestamp)),
        );

        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let encoded = capture.encode(encoding).expect("raw capture should encode");
            let decoded = PevcapCapture::decode(&encoded, encoding)
                .expect("invalid source values remain structurally readable");
            let observation = decoded
                .locations
                .last()
                .expect("invalid observation is retained");
            assert_eq!(
                observation.location.latitude_degrees.to_bits(),
                latitude.to_bits()
            );
            assert_eq!(
                observation
                    .source_timestamp_unix_seconds
                    .expect("raw source timestamp remains present")
                    .to_bits(),
                source_timestamp.to_bits()
            );
            assert_eq!(
                observation
                    .location
                    .horizontal_accuracy_meters
                    .unwrap()
                    .to_bits(),
                (-1.0_f64).to_bits()
            );
            assert_eq!(
                observation
                    .location
                    .speed_meters_per_second
                    .unwrap()
                    .to_bits(),
                speed.to_bits()
            );
            assert_eq!(observation.simulated, Some(false));
            assert_eq!(observation.produced_by_accessory, Some(true));
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_replay_preflight_preserves_late_link_up_behavior() {
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::outbound_write(
                    ms(1),
                    characteristic,
                    WriteMode::WithoutResponse,
                    Bytes::from_static(b"N"),
                ),
                PevcapRecord::link_up(ms(2), None),
            ],
        );
        let input = capture.to_jsonl().expect("capture should encode");
        let mut reader = PevcapReader::new(Cursor::new(input.into_bytes()), PevcapEncoding::Jsonl)
            .expect("streaming JSONL reader should validate the header");
        let mut host = HostSession::new(RecordingSession::default());
        let mut outputs = Vec::new();
        let stats = reader
            .replay_into_host_with_known_link_up(
                PevcapReplayMode::Whole,
                &mut host,
                &mut outputs,
                true,
            )
            .expect("streaming replay should decode late LinkUp");

        assert_eq!(stats.replay_input_count, 1);
        assert!(matches!(
            outputs.as_slice(),
            [SessionOutput::Event(DeviceEvent::LinkUp(_))]
        ));
    }

    #[test]
    fn capture_session_labels_match_hardware_corpus_taxonomy() {
        assert_eq!(
            CaptureSessionLabel::ALL.map(CaptureSessionLabel::slug),
            [
                "powered_on_stationary",
                "rolling_forward",
                "rolling_backward",
                "lifted_wheel",
                "charging",
                "headlight_toggled",
                "horn",
                "ride_mode_change",
                "alarm_change",
                "bms_screen",
                "disconnect_reconnect",
                "power_cycle",
                "ride",
                "balancing",
                "low_beam_on",
                "low_beam_off",
                "high_beam_on",
                "high_beam_off",
                "pedals_hard",
                "pedals_medium",
                "pedals_soft",
                "reset_trip",
                "software_lock",
                "software_unlock",
                "tiltback_speed",
                "alarm_speed",
                "angle_adjustment",
                "ride_mode",
                "pwm_percent",
                "pedal_hardness",
                "display_brightness",
                "dynamic_assist",
                "pedal_dip_compensation",
                "lateral_cutoff",
                "voltage_correction",
                "display_units",
                "brake_overpressure_alarm",
                "beeper_volume",
                "roll_angle_mode",
                "led_pattern",
            ]
        );
    }

    #[test]
    fn capture_session_label_annotations_are_stable_pevcap_metadata() {
        let label = CaptureSessionLabel::Charging.annotation();
        let header = PevcapHeader::new(
            wc(1_725_000_000_000),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[label.as_str()],
        )
        .expect("header should validate");

        assert_eq!(label, "capture_label=charging");
        assert_eq!(header.annotations.as_slice(), &[label]);
    }

    #[test]
    fn capture_privacy_distribution_and_evidence_annotations_are_stable() {
        let annotations = [
            CapturePrivacy::Private.annotation(),
            CapturePrivacy::Redacted.annotation(),
            CaptureDistribution::Redistributable.annotation(),
            CaptureEvidence::HardwareTested.annotation(),
            CaptureEvidence::Inferred.annotation(),
            CaptureEvidence::Unverified.annotation(),
        ];

        assert_eq!(
            annotations,
            [
                "capture_privacy=private",
                "capture_privacy=redacted",
                "capture_distribution=redistributable",
                "capture_evidence=hardware_tested",
                "capture_evidence=inferred",
                "capture_evidence=unverified",
            ]
        );
    }

    #[test]
    fn capture_privacy_provenance_annotations_are_pevcap_metadata() {
        let label = CaptureSessionLabel::PoweredOnStationary.annotation();
        let privacy = CapturePrivacy::Redacted.annotation();
        let distribution = CaptureDistribution::Redistributable.annotation();
        let evidence = CaptureEvidence::HardwareTested.annotation();
        let header = PevcapHeader::new(
            wc(1_725_000_000_000),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[
                label.as_str(),
                privacy.as_str(),
                distribution.as_str(),
                evidence.as_str(),
            ],
        )
        .expect("header should validate");

        assert_eq!(
            header.annotations.as_slice(),
            &[label, privacy, distribution, evidence]
        );
    }

    #[test]
    fn pevcap_header_preserves_metadata_and_bounded_evidence() {
        let service = GattChannel::from_bytes([0x11; 16]);
        let fingerprint = GattFingerprint {
            service,
            characteristic: GattChannel::from_bytes([0x22; 16]),
            roles: GattRoles::empty().with_read().with_write().with_notify(),
            verification: VerificationStatus::HardwareVerified,
        };
        let header = PevcapHeader::new(
            wc(1_725_000_000_000),
            "darwin",
            Some(write_len(185)),
            &[service],
            &[fingerprint],
            None,
            Some(PevcapResolvedIdentity {
                protocol_family: Some(ProtocolFamily::VeteranLeaperkimNosfet),
                model: Some(VerifiedValue {
                    value: "NOSFET Aero".to_owned(),
                    verification: VerificationStatus::HardwareVerified,
                }),
                firmware: Some(VerifiedValue {
                    value: "3.8.12".to_owned(),
                    verification: VerificationStatus::SourceAndHardwareVerified,
                }),
            }),
            "0.1.0",
            [0xAB; 32],
            &["capture", "demo"],
        )
        .expect("header should validate");

        assert_eq!(header.wall_clock_start_unix_ms, wc(1_725_000_000_000));
        assert_eq!(header.platform_id, "darwin");
        assert_eq!(header.write_limit, Some(write_len(185)));
        assert_eq!(header.advertised_services.as_slice(), &[service]);
        assert_eq!(header.gatt_fingerprints.as_slice(), &[fingerprint]);
        assert_eq!(
            header
                .resolved_identity
                .as_ref()
                .map(|resolved| resolved.model.as_ref().map(|model| model.value.as_str())),
            Some(Some("NOSFET Aero"))
        );
        assert_eq!(
            header
                .resolved_identity
                .as_ref()
                .and_then(|resolved| resolved.model.as_ref().map(|model| model.verification)),
            Some(VerificationStatus::HardwareVerified)
        );
        assert_eq!(
            header
                .resolved_identity
                .as_ref()
                .and_then(|resolved| resolved
                    .firmware
                    .as_ref()
                    .map(|firmware| firmware.verification)),
            Some(VerificationStatus::SourceAndHardwareVerified)
        );
        assert_eq!(header.library_version, "0.1.0");
        assert_eq!(header.registry_hash, [0xAB; 32]);
        assert_eq!(
            header.annotations.as_slice(),
            &["capture".to_owned(), "demo".to_owned()]
        );
    }

    #[test]
    fn pevcap_header_accepts_live_aero_gatt_inventory_size() {
        let service = GattChannel::from_bytes([0xFE; 16]);
        let mut gatt = Vec::new();
        for index in 0_u8..10 {
            gatt.push(GattFingerprint {
                service,
                characteristic: GattChannel::from_bytes([index; 16]),
                roles: GattRoles::empty().with_read(),
                verification: VerificationStatus::HardwareVerified,
            });
        }

        let header = PevcapHeader::new(
            wc(1_725_000_000_000),
            "8de871ff-6aa1-a767-34dd-608e584b610e",
            Some(write_len(185)),
            &[service],
            &gatt,
            None,
            Some(PevcapResolvedIdentity {
                protocol_family: Some(ProtocolFamily::VeteranLeaperkimNosfet),
                model: Some(VerifiedValue {
                    value: "NF2557".to_owned(),
                    verification: VerificationStatus::HardwareVerified,
                }),
                firmware: None,
            }),
            "0.1.0",
            [0xAB; 32],
            &["capture_label=powered_on_stationary"],
        )
        .expect("live Aero GATT inventory should fit in PEVCAP");

        assert_eq!(header.gatt_fingerprints.len(), 10);
    }

    #[test]
    fn pevcap_header_keeps_resolver_context_at_eight_entries() {
        let header = PevcapHeader::new(
            wc(0),
            "linux",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let accepted = header
            .clone()
            .with_resolver_context(&["evidence"; 8], &["warning"; 8])
            .expect("eight resolver entries should fit");
        assert_eq!(accepted.resolver_evidence.len(), 8);
        assert_eq!(accepted.resolver_warnings.len(), 8);

        for (evidence, warnings, field) in [
            (
                &["entry"; 9][..],
                &[][..],
                PevcapHeaderField::ResolverEvidence,
            ),
            (
                &[][..],
                &["entry"; 9][..],
                PevcapHeaderField::ResolverWarnings,
            ),
        ] {
            assert_eq!(
                header.clone().with_resolver_context(evidence, warnings),
                Err(PevcapHeaderError::TooManyItems {
                    field,
                    len: 9,
                    max: 8
                })
            );
        }
    }

    #[test]
    fn pevcap_header_rejects_oversized_annotations() {
        let annotations = ["note"; PEVCAP_MAX_ANNOTATIONS + 1];
        let error = PevcapHeader::new(
            wc(0),
            "linux",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0x00; 32],
            &annotations,
        )
        .expect_err("header should reject oversized annotations");

        assert_eq!(
            error,
            PevcapHeaderError::TooManyItems {
                field: PevcapHeaderField::Annotations,
                len: PEVCAP_MAX_ANNOTATIONS + 1,
                max: PEVCAP_MAX_ANNOTATIONS,
            }
        );
    }

    #[test]
    fn pevcap_records_preserve_direction_modes_and_bytes() {
        let characteristic = GattChannel::from_bytes([0x33; 16]);
        let service = GattChannel::from_bytes([0x44; 16]);
        let write = PevcapRecord::outbound_write(
            ms(7),
            characteristic,
            WriteMode::WithoutResponse,
            Bytes::from_static(&[0x01, 0x23, 0xab]),
        );
        let notification = PevcapRecord::inbound_notification(
            ms(9),
            characteristic,
            service,
            Bytes::from_static(&[0xde, 0xad, 0xbe, 0xef]),
        );

        assert_eq!(write.direction, PevcapDirection::Outbound);
        assert_eq!(write.characteristic, characteristic);
        assert_eq!(write.service, None);
        assert_eq!(write.write_mode, Some(WriteMode::WithoutResponse));
        assert_eq!(write.bytes.as_ref(), &[0x01, 0x23, 0xab]);
        assert_eq!(notification.direction, PevcapDirection::Inbound);
        assert_eq!(notification.characteristic, characteristic);
        assert_eq!(notification.service, Some(service));
        assert_eq!(notification.write_mode, None);
        assert_eq!(notification.bytes.as_ref(), &[0xde, 0xad, 0xbe, 0xef]);
    }

    #[test]
    fn write_disposition_aggregate_ranks_rejection_over_cancellation() {
        use PevcapWriteDisposition::{Cancelled, Queued, Rejected, Submitted};

        assert_eq!(PevcapWriteDisposition::aggregate(&[]), Rejected);
        assert_eq!(
            PevcapWriteDisposition::aggregate(&[Rejected, Cancelled, Submitted]),
            Rejected
        );
        assert_eq!(
            PevcapWriteDisposition::aggregate(&[Cancelled, Submitted]),
            Rejected
        );
        assert_eq!(
            PevcapWriteDisposition::aggregate(&[Cancelled, Queued]),
            Cancelled
        );
        assert_eq!(
            PevcapWriteDisposition::aggregate(&[Submitted, Queued]),
            Queued
        );
        assert_eq!(
            PevcapWriteDisposition::aggregate(&[Submitted, Submitted]),
            Submitted
        );
        assert_eq!(PevcapWriteDisposition::aggregate(&[Queued]), Queued);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_write_receipts_round_trip_all_dispositions() {
        let mut capture = sample_pevcap_capture();
        capture.records = [
            PevcapWriteDisposition::Queued,
            PevcapWriteDisposition::Submitted,
            PevcapWriteDisposition::Rejected,
            PevcapWriteDisposition::Cancelled,
        ]
        .into_iter()
        .map(|disposition| {
            let mut record = PevcapRecord::outbound_write(
                ms(7),
                GattChannel::from_bytes([0x33; 16]),
                WriteMode::WithoutResponse,
                Bytes::from_static(&[0x01, 0x23]),
            );
            record.write_receipt = Some(PevcapWriteReceipt {
                write_id: PevcapNativeWriteId::new(u64::MAX),
                disposition,
            });
            record
        })
        .collect();
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture.encode(encoding).expect("receipt capture encodes");
            let decoded = PevcapCapture::decode(&bytes, encoding).expect("receipts decode");
            assert_eq!(decoded, capture);
            let mut reader = PevcapReader::new(Cursor::new(bytes), encoding).expect("reader opens");
            for expected in &capture.records {
                assert_eq!(
                    reader.next_record().expect("receipt streams"),
                    Some(expected.clone())
                );
            }
            assert_eq!(reader.next_record().expect("stream ends"), None);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_optional_write_receipts_remain_unknown() {
        let capture = sample_pevcap_capture();
        assert!(
            capture
                .records
                .iter()
                .any(|record| record.direction == PevcapDirection::Outbound)
        );
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture
                .encode(encoding)
                .expect("current capture without a receipt encodes");
            assert!(
                !bytes
                    .windows(b"write_receipt".len())
                    .any(|window| window == b"write_receipt")
            );
            let decoded = PevcapCapture::decode(&bytes, encoding)
                .expect("current capture without a receipt decodes");
            assert!(
                decoded
                    .records
                    .iter()
                    .all(|record| record.write_receipt.is_none())
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_write_receipts_do_not_double_count_replay_or_comparison() {
        let unreceipted = sample_pevcap_capture();
        let expected = replay_outputs(&unreceipted, PevcapReplayMode::Whole);
        let mut capture = unreceipted.clone();
        for (write_id, disposition) in [
            (1, PevcapWriteDisposition::Queued),
            (1, PevcapWriteDisposition::Submitted),
            (2, PevcapWriteDisposition::Queued),
            (2, PevcapWriteDisposition::Rejected),
            (3, PevcapWriteDisposition::Queued),
            (3, PevcapWriteDisposition::Cancelled),
        ] {
            let mut record = unreceipted.records[0].clone();
            record.write_receipt = Some(PevcapWriteReceipt {
                write_id: PevcapNativeWriteId::new(write_id),
                disposition,
            });
            capture.records.push(record);
        }
        assert_eq!(replay_outputs(&capture, PevcapReplayMode::Whole), expected);
        assert_eq!(
            capture.replay_input_count(),
            unreceipted.replay_input_count()
        );
        let lengths = capture.arbitrary_notification_chunk_lengths();
        assert_eq!(
            capture
                .compare_replay_chunks(RecordingSession::default, &lengths)
                .unwrap(),
            unreceipted
                .compare_replay_chunks(RecordingSession::default, &lengths)
                .unwrap(),
        );
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture.encode(encoding).unwrap();
            let mut reader = PevcapReader::new(Cursor::new(&bytes), encoding).unwrap();
            let mut host = HostSession::new(RecordingSession::default());
            let mut outputs = Vec::new();
            let stats = reader
                .replay_into_host(PevcapReplayMode::Whole, &mut host, &mut outputs)
                .unwrap();
            assert_eq!(outputs, expected);
            assert_eq!(stats.replay_input_count, unreceipted.replay_input_count());
            let mut reader = PevcapReader::new(Cursor::new(&bytes), encoding).unwrap();
            let (events, stats) = reader
                .replay_semantic_events(PevcapReplayMode::Whole, RecordingSession::default())
                .unwrap();
            assert_eq!(
                events.len(),
                1,
                "only the synthetic link-up is semantic output"
            );
            assert_eq!(stats.replay_input_count, unreceipted.replay_input_count());
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_write_receipts_reject_non_outbound_metadata() {
        for mut record in [
            PevcapRecord::link_up(ms(1), None),
            PevcapRecord::link_down(ms(2)),
            PevcapRecord::inbound_notification(
                ms(3),
                GattChannel::from_bytes([0x33; 16]),
                GattChannel::from_bytes([0x44; 16]),
                Bytes::from_static(&[0x01]),
            ),
        ] {
            record.write_receipt = Some(PevcapWriteReceipt {
                write_id: PevcapNativeWriteId::new(1),
                disposition: PevcapWriteDisposition::Submitted,
            });
            assert_eq!(
                PevcapRecordJson::from(&record).try_into_record(),
                Err(PevcapRecordError::UnexpectedWriteReceipt),
            );
            let mut capture = sample_pevcap_capture();
            capture.records = vec![record];
            for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
                let bytes = capture.encode(encoding).expect("malformed fixture encodes");
                assert!(PevcapCapture::decode(&bytes, encoding).is_err());
            }
        }
    }

    #[test]
    fn pevcap_records_preserve_optional_request_target() {
        let characteristic = GattChannel::from_bytes([0x33; 16]);
        let target = RequestTarget::VescCanController {
            controller_id: VescControllerId::new(7),
        };
        let write = PevcapRecord::targeted_outbound_write(
            ms(7),
            characteristic,
            WriteMode::WithoutResponse,
            Bytes::from_static(&[0x01, 0x23]),
            target,
        );

        assert_eq!(write.target, Some(target));
        assert_eq!(write.direction, PevcapDirection::Outbound);
        assert_eq!(write.write_mode, Some(WriteMode::WithoutResponse));
    }

    #[test]
    fn phone_location_canonicalizes_optional_sentinels_without_losing_fix() {
        let location = PevcapPhoneLocation {
            wall_clock_unix_ms: 1_725_000_000_000,
            latitude_degrees: 39.739_235_8,
            longitude_degrees: -104.990_251,
            altitude_meters: 1_609.344,
            horizontal_accuracy_meters: Some(0.8),
            vertical_accuracy_meters: Some(f64::NAN),
            speed_meters_per_second: Some(-1.0),
            speed_accuracy_meters_per_second: Some(f64::INFINITY),
            course_degrees: Some(0.0),
            course_accuracy_degrees: Some(-1.0),
        };

        let canonical = location.canonical().expect("coordinates remain usable");
        assert_eq!(canonical.horizontal_accuracy_meters, Some(0.8));
        assert_eq!(canonical.vertical_accuracy_meters, None);
        assert_eq!(canonical.speed_meters_per_second, None);
        assert_eq!(canonical.speed_accuracy_meters_per_second, None);
        assert_eq!(canonical.course_degrees, Some(0.0));
        assert_eq!(canonical.course_accuracy_degrees, None);

        let invalid_course = PevcapPhoneLocation {
            course_degrees: Some(-1.0),
            ..location
        };
        assert_eq!(invalid_course.canonical().unwrap().course_degrees, None);
    }

    #[test]
    fn phone_location_canonicalization_rejects_invalid_required_fields() {
        let base = PevcapPhoneLocation {
            wall_clock_unix_ms: 1,
            latitude_degrees: 0.0,
            longitude_degrees: 0.0,
            altitude_meters: 0.0,
            horizontal_accuracy_meters: None,
            vertical_accuracy_meters: None,
            speed_meters_per_second: None,
            speed_accuracy_meters_per_second: None,
            course_degrees: None,
            course_accuracy_degrees: None,
        };

        assert_eq!(
            PevcapPhoneLocation {
                wall_clock_unix_ms: 0,
                ..base
            }
            .canonical(),
            Err(PevcapPhoneLocationError::MissingWallClockTimestamp)
        );
        assert_eq!(
            PevcapPhoneLocation {
                latitude_degrees: 91.0,
                ..base
            }
            .canonical(),
            Err(PevcapPhoneLocationError::InvalidLatitude)
        );
        assert_eq!(
            PevcapPhoneLocation {
                longitude_degrees: 181.0,
                ..base
            }
            .canonical(),
            Err(PevcapPhoneLocationError::InvalidLongitude)
        );
        assert_eq!(
            PevcapPhoneLocation {
                altitude_meters: f64::NAN,
                ..base
            }
            .canonical(),
            Err(PevcapPhoneLocationError::InvalidAltitude)
        );
    }

    #[test]
    fn pevcap_capture_wraps_header_and_records() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(185)),
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0x11; 32],
            &[],
        )
        .expect("header should validate");
        let records = vec![PevcapRecord::outbound_write(
            ms(1),
            GattChannel::from_bytes([0x55; 16]),
            WriteMode::WithResponse,
            Bytes::from_static(&[0x10]),
        )];

        let capture = PevcapCapture::new(header.clone(), records.clone());

        assert_eq!(capture.version, PevcapFormatVersion::current());
        assert_eq!(capture.header, header);
        assert_eq!(capture.records, records);
    }

    #[test]
    fn pevcap_capture_replays_inbound_notifications_into_host() {
        let service = GattChannel::from_bytes([0x44; 16]);
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(23)),
            &[service],
            &[],
            None,
            None,
            "0.1.0",
            [0x11; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::outbound_write(
                    ms(7),
                    characteristic,
                    WriteMode::WithoutResponse,
                    Bytes::from_static(b"N"),
                ),
                PevcapRecord::inbound_notification(
                    ms(9),
                    characteristic,
                    service,
                    Bytes::from_static(b"NAME=Falcon"),
                ),
                PevcapRecord::inbound_notification(
                    ms(11),
                    characteristic,
                    service,
                    Bytes::from_static(b"55aa"),
                ),
            ],
        );

        let outputs = replay_outputs(&capture, PevcapReplayMode::Whole);
        assert_eq!(capture.replay_input_count(), 3);
        assert!(matches!(
            outputs[0],
            SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
                monotonic_ms,
                max_write_len: Some(max_write_len),
            })) if monotonic_ms == ms(0) && max_write_len == write_len(23)
        ));
        assert!(matches!(
            &outputs[1],
            SessionOutput::NotificationIngest(crate::NotificationIngestOutcome::Ignored {
                evidence,
                reason: crate::IgnoredNotificationReason::WrongChannel,
            }) if evidence.monotonic_ms == ms(9)
        ));
        assert!(matches!(
            &outputs[2],
            SessionOutput::NotificationIngest(crate::NotificationIngestOutcome::Ignored {
                evidence,
                reason: crate::IgnoredNotificationReason::WrongChannel,
            }) if evidence.monotonic_ms == ms(11)
        ));
        assert_eq!(
            replayed_bytes(&capture, PevcapReplayMode::Whole),
            b"NAME=Falcon55aa"
        );
    }

    #[test]
    fn pevcap_capture_preserves_explicit_link_lifecycle_replay_order() {
        let service = GattChannel::from_bytes([0x44; 16]);
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(23)),
            &[service],
            &[],
            None,
            None,
            "0.1.0",
            [0x11; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::link_up(ms(5), Some(write_len(23))),
                PevcapRecord::inbound_notification(
                    ms(9),
                    characteristic,
                    service,
                    Bytes::from_static(b"NAME=Falcon"),
                ),
                PevcapRecord::link_down(ms(12)),
                PevcapRecord::link_up(ms(20), Some(write_len(23))),
                PevcapRecord::inbound_notification(
                    ms(21),
                    characteristic,
                    service,
                    Bytes::from_static(b"55aa"),
                ),
            ],
        );

        let outputs = replay_outputs(&capture, PevcapReplayMode::Whole);
        assert_eq!(capture.replay_input_count(), 5);
        assert!(matches!(
            outputs[0],
            SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
                monotonic_ms,
                max_write_len: Some(max_write_len),
            })) if monotonic_ms == ms(5) && max_write_len == write_len(23)
        ));
        assert!(matches!(
            outputs[2],
            SessionOutput::Event(DeviceEvent::LinkDown)
        ));
        assert!(matches!(
            outputs[3],
            SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
                monotonic_ms,
                max_write_len: Some(max_write_len),
            })) if monotonic_ms == ms(20) && max_write_len == write_len(23)
        ));
        assert_eq!(
            replayed_bytes(&capture, PevcapReplayMode::Whole),
            b"NAME=Falcon55aa"
        );
    }

    #[test]
    fn pevcap_capture_without_inbound_records_has_only_link_replay_input() {
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            None,
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![PevcapRecord::outbound_write(
                ms(7),
                characteristic,
                WriteMode::WithoutResponse,
                Bytes::from_static(b"N"),
            )],
        );

        let outputs = replay_outputs(&capture, PevcapReplayMode::Whole);
        assert_eq!(capture.replay_input_count(), 1);
        assert!(matches!(
            outputs.as_slice(),
            [SessionOutput::Event(DeviceEvent::LinkUp(LinkInfo {
                monotonic_ms,
                max_write_len: None,
            }))] if *monotonic_ms == ms(0)
        ));
    }

    #[test]
    fn pevcap_capture_replay_records_can_split_notifications_to_single_bytes() {
        let characteristic = GattChannel::from_bytes([0x55; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(128)),
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![PevcapRecord::inbound_notification(
                ms(9),
                characteristic,
                characteristic,
                Bytes::from_static(b"abc"),
            )],
        );

        let outputs = replay_outputs(&capture, PevcapReplayMode::OneByte);
        assert_eq!(outputs.len(), 4);
        assert_eq!(replayed_bytes(&capture, PevcapReplayMode::OneByte), b"abc");
        assert!(outputs[1..].iter().all(|output| {
            matches!(
                output,
                SessionOutput::NotificationIngest(
                    crate::NotificationIngestOutcome::Ignored {
                        evidence,
                        reason: crate::IgnoredNotificationReason::WrongChannel,
                    }
                ) if evidence.len == NotificationByteLen::from_bytes(1)
            )
        }));
    }

    #[test]
    fn pevcap_capture_replay_records_can_apply_arbitrary_notification_chunks() {
        let characteristic = GattChannel::from_bytes([0x66; 16]);
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(128)),
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![PevcapRecord::inbound_notification(
                ms(9),
                characteristic,
                characteristic,
                Bytes::from_static(b"abcd"),
            )],
        );

        let lengths = [
            NotificationChunkLen::from_bytes(2),
            NotificationChunkLen::from_bytes(1),
        ];
        let outputs = replay_outputs(&capture, PevcapReplayMode::Lengths(&lengths));
        assert_eq!(outputs.len(), 4);
        assert_eq!(
            replayed_bytes(&capture, PevcapReplayMode::Lengths(&lengths)),
            b"abcd"
        );
        assert!(matches!(
            &outputs[1],
            SessionOutput::NotificationIngest(crate::NotificationIngestOutcome::Ignored {
                evidence,
                reason: crate::IgnoredNotificationReason::WrongChannel,
            }) if evidence.len == NotificationByteLen::from_bytes(2)
        ));
    }

    proptest! {
        #[test]
        fn pevcap_arbitrary_notification_chunks_preserve_replay_payloads(
            payload in proptest::collection::vec(any::<u8>(), 1..64),
            lengths in proptest::collection::vec(0usize..12, 0..16),
        ) {
            let characteristic = GattChannel::from_bytes([0x77; 16]);
            let header = PevcapHeader::new(
                wc(1),
                "darwin",
                Some(write_len(128)),
                &[],
                &[],
                None,
                None,
                "0.1.0",
                [0; 32],
                &[],
            )
            .expect("header should validate");
            let capture = PevcapCapture::new(
                header,
                vec![PevcapRecord::inbound_notification(ms(9),
                    characteristic,
                    characteristic,
                    payload.clone(),
                )],
            );

            let chunk_lengths = lengths
                .into_iter()
                .map(NotificationChunkLen::from_bytes)
                .collect::<Vec<_>>();

            prop_assert_eq!(
                replayed_bytes(&capture, PevcapReplayMode::Lengths(&chunk_lengths)),
                payload,
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_jsonl_round_trips_header_and_ordered_records() {
        let service = GattChannel::from_bytes([0xFE; 16]);
        let characteristic = GattChannel::from_bytes([0xE1; 16]);
        let can_target = RequestTarget::VescCanController {
            controller_id: VescControllerId::new(7),
        };
        let header = PevcapHeader::new(
            wc(1_725_000_123_456),
            "darwin",
            Some(write_len(182)),
            &[service],
            &[GattFingerprint {
                service,
                characteristic,
                roles: GattRoles::empty()
                    .with_write_without_response()
                    .with_notify(),
                verification: VerificationStatus::HardwareVerified,
            }],
            None,
            Some(PevcapResolvedIdentity {
                protocol_family: Some(ProtocolFamily::BegodeGotway),
                model: Some(VerifiedValue {
                    value: "Begode Falcon".to_owned(),
                    verification: VerificationStatus::Inferred,
                }),
                firmware: None,
            }),
            "0.1.0",
            [0x42; 32],
            &["identity_confidence=Model", "battery=84v"],
        )
        .expect("header should validate");
        let header = header
            .with_resolver_context(
                &[
                    "selected_session_key=begode-falcon-read-only",
                    "resolved_model=Begode Falcon",
                ],
                &["missing_falcon_battery_voltage_evidence"],
            )
            .expect("resolver context should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::targeted_outbound_write(
                    ms(7),
                    characteristic,
                    WriteMode::WithoutResponse,
                    Bytes::from_static(b"N"),
                    can_target,
                ),
                PevcapRecord::inbound_notification(
                    ms(9),
                    characteristic,
                    service,
                    Bytes::from_static(b"NAME=Falcon"),
                ),
            ],
        );

        let jsonl = capture.to_jsonl().expect("capture serializes");
        let decoded = PevcapCapture::from_jsonl(&jsonl).expect("capture deserializes");

        assert_eq!(decoded, capture);
        assert_eq!(decoded.records[0].target, Some(can_target));
        assert_eq!(
            decoded.header.resolver_evidence.as_slice(),
            &[
                "selected_session_key=begode-falcon-read-only".to_owned(),
                "resolved_model=Begode Falcon".to_owned(),
            ]
        );
        assert_eq!(
            decoded.header.resolver_warnings.as_slice(),
            &["missing_falcon_battery_voltage_evidence".to_owned()]
        );
        assert_eq!(jsonl.lines().count(), 3);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_jsonl_round_trips_link_lifecycle_records() {
        let header = PevcapHeader::new(
            wc(1),
            "darwin",
            Some(write_len(23)),
            &[],
            &[],
            None,
            None,
            "0.1.0",
            [0x42; 32],
            &[],
        )
        .expect("header should validate");
        let capture = PevcapCapture::new(
            header,
            vec![
                PevcapRecord::link_up(ms(5), Some(write_len(23))),
                PevcapRecord::link_down(ms(12)),
            ],
        );

        let jsonl = capture.to_jsonl().expect("capture serializes");
        let decoded = PevcapCapture::from_jsonl(&jsonl).expect("capture deserializes");

        assert_eq!(decoded, capture);
        assert!(jsonl.contains(r#""direction":"LinkUp""#));
        assert!(jsonl.contains(r#""direction":"LinkDown""#));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_jsonl_requires_first_line_header() {
        let err = PevcapCapture::from_jsonl(
            r#"{"kind":"record","record":{"monotonic_ms":1,"direction":"Inbound","characteristic":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"service":null,"write_mode":null,"bytes":[]}}"#,
        )
        .expect_err("record before header is invalid");

        assert!(matches!(err, PevcapJsonlError::MissingHeader));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_jsonl_rejects_malformed_inbound_record_before_replay() {
        let source = sample_pevcap_capture()
            .to_jsonl()
            .expect("capture serializes");
        let mut lines = source.lines().map(str::to_owned).collect::<Vec<_>>();
        lines[2] = lines[2].replace(
            r#""service":[254,254,254,254,254,254,254,254,254,254,254,254,254,254,254,254]"#,
            r#""service":null"#,
        );
        let jsonl = lines.join("\n");

        let err = PevcapCapture::from_jsonl(&jsonl)
            .expect_err("inbound notification without service is malformed");

        assert!(matches!(
            err,
            PevcapJsonlError::Record {
                line: 3,
                source: PevcapRecordError::MissingInboundService,
            }
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_round_trips_header_and_ordered_records() {
        let mut capture = sample_pevcap_capture();
        let target = RequestTarget::VescCanController {
            controller_id: VescControllerId::new(9),
        };
        capture.records[0].target = Some(target);

        let binary = capture.to_binary().expect("capture serializes");
        let decoded = PevcapCapture::from_binary(&binary).expect("capture deserializes");

        assert!(binary.starts_with(&PEVCAP_MAGIC));
        assert_eq!(decoded, capture);
        assert_eq!(decoded.records[0].target, Some(target));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_unframed_record_count_before_allocating() {
        let capture = PevcapCapture::new(
            PevcapHeader::new(
                wc(1),
                "darwin",
                None,
                &[],
                &[],
                None,
                None,
                "0.1.0",
                [0; 32],
                &[],
            )
            .expect("header should validate"),
            vec![],
        );
        let mut binary = capture.to_binary().expect("empty capture should encode");
        let header_len = u32::from_le_bytes(binary[12..16].try_into().unwrap()) as usize;
        let count_offset = 16 + header_len;
        binary[count_offset..count_offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());

        assert!(matches!(
            PevcapCapture::from_binary(&binary),
            Err(PevcapBinaryError::Truncated {
                section: PevcapBinarySection::Record
            })
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_unframed_location_count_before_allocating() {
        let capture = PevcapCapture::new(
            PevcapHeader::new(
                wc(1),
                "darwin",
                None,
                &[],
                &[],
                None,
                None,
                "0.1.0",
                [0; 32],
                &[],
            )
            .expect("header should validate"),
            vec![],
        );
        let mut binary = capture.to_binary().expect("empty capture should encode");
        let header_len = u32::from_le_bytes(binary[12..16].try_into().unwrap()) as usize;
        let location_count_offset = 16 + header_len + 4;
        binary[location_count_offset..location_count_offset + 4]
            .copy_from_slice(&u32::MAX.to_le_bytes());

        assert!(matches!(
            PevcapCapture::from_binary(&binary),
            Err(PevcapBinaryError::Truncated {
                section: PevcapBinarySection::Location
            })
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_binary_rejects_oversized_payload_before_allocating() {
        let capture = PevcapCapture::new(
            PevcapHeader::new(
                wc(1),
                "darwin",
                None,
                &[],
                &[],
                None,
                None,
                "0.1.0",
                [0; 32],
                &[],
            )
            .expect("header should validate"),
            vec![],
        );
        let mut binary = capture.to_binary().expect("empty capture should encode");
        let header_len = u32::from_le_bytes(binary[12..16].try_into().unwrap()) as usize;
        let count_offset = 16 + header_len;
        binary[count_offset..count_offset + 4].copy_from_slice(&1_u32.to_le_bytes());
        binary.splice(count_offset + 4..count_offset + 4, u32::MAX.to_le_bytes());

        let mut reader = PevcapReader::new(Cursor::new(binary), PevcapEncoding::Binary)
            .expect("streaming reader should validate the header");
        assert!(matches!(
            reader.next_record(),
            Err(PevcapStreamError::Binary(
                PevcapBinaryError::PayloadTooLarge {
                    section: PevcapBinarySection::Record,
                    len,
                    max,
                }
            )) if len == u32::MAX as usize && max == PEVCAP_MAX_STREAM_PAYLOAD_BYTES
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn streaming_jsonl_rejects_oversized_lines_before_parsing() {
        let header = sample_pevcap_capture()
            .to_jsonl()
            .expect("capture should encode");
        let input = format!("{}{}", header, "x".repeat(PEVCAP_MAX_JSONL_LINE_BYTES + 1));
        let mut reader = PevcapReader::new(Cursor::new(input.into_bytes()), PevcapEncoding::Jsonl)
            .expect("streaming reader should validate the header");
        loop {
            match reader.next_record() {
                Err(PevcapStreamError::Jsonl(PevcapJsonlError::LineTooLong { max })) => {
                    assert_eq!(max, PEVCAP_MAX_JSONL_LINE_BYTES);
                    break;
                }
                Ok(Some(_)) => {}
                other => panic!("expected oversized line error, got {other:?}"),
            }
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_malformed_record_payload_before_replay() {
        let mut capture = sample_pevcap_capture();
        capture.records[1].service = None;

        let binary = capture.to_binary().expect("malformed capture serializes");
        let error = PevcapCapture::from_binary(&binary).expect_err("record should be rejected");

        assert!(matches!(
            error,
            PevcapBinaryError::Record(PevcapRecordError::MissingInboundService)
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_bad_magic() {
        let mut binary = sample_pevcap_capture()
            .to_binary()
            .expect("capture serializes");
        if let Some(first) = binary.first_mut() {
            *first = b'X';
        }

        let error = PevcapCapture::from_binary(&binary).expect_err("magic should be rejected");

        assert!(matches!(error, PevcapBinaryError::InvalidMagic));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_unsupported_version() {
        let mut binary = sample_pevcap_capture()
            .to_binary()
            .expect("capture serializes");
        let major_start = PEVCAP_MAGIC.len();
        let major_end = major_start + 2;
        binary
            .splice(major_start..major_end, 2_u16.to_le_bytes())
            .for_each(drop);

        let error = PevcapCapture::from_binary(&binary).expect_err("version should be rejected");

        assert!(matches!(
            error,
            PevcapBinaryError::UnsupportedVersion {
                version: PevcapFormatVersion {
                    major: 2,
                    minor: PEVCAP_VERSION_MINOR
                }
            }
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_truncated_header() {
        let mut binary = sample_pevcap_capture()
            .to_binary()
            .expect("capture serializes");
        let header_len_start = PEVCAP_MAGIC.len() + 4;
        let header_len_end = header_len_start + PEVCAP_BINARY_LENGTH_PREFIX_BYTES;
        binary
            .splice(header_len_start..header_len_end, 4_u32.to_le_bytes())
            .for_each(drop);
        binary.truncate(header_len_end + 2);

        let error = PevcapCapture::from_binary(&binary).expect_err("header should be truncated");

        assert!(matches!(
            error,
            PevcapBinaryError::Truncated {
                section: PevcapBinarySection::Header
            }
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_truncated_record() {
        let mut binary = sample_pevcap_capture()
            .to_binary()
            .expect("capture serializes");
        // Cut inside the first transport payload, independently of later sections.
        let header_length_start = PEVCAP_MAGIC.len() + 4;
        let header_length_end = header_length_start + PEVCAP_BINARY_LENGTH_PREFIX_BYTES;
        let header_length = usize::try_from(u32::from_le_bytes(
            binary[header_length_start..header_length_end]
                .try_into()
                .unwrap(),
        ))
        .unwrap();
        let record_length_start =
            header_length_end + header_length + PEVCAP_BINARY_LENGTH_PREFIX_BYTES;
        let record_length_end = record_length_start + PEVCAP_BINARY_LENGTH_PREFIX_BYTES;
        let record_length = usize::try_from(u32::from_le_bytes(
            binary[record_length_start..record_length_end]
                .try_into()
                .unwrap(),
        ))
        .unwrap();
        binary.truncate(record_length_end + record_length - 1);

        let error = PevcapCapture::from_binary(&binary).expect_err("record should be truncated");

        assert!(matches!(
            error,
            PevcapBinaryError::Truncated {
                section: PevcapBinarySection::Record
            }
        ));
        let mut reader = PevcapReader::new(binary.as_slice(), PevcapEncoding::Binary).unwrap();
        assert!(matches!(
            reader.next_record(),
            Err(PevcapStreamError::Binary(PevcapBinaryError::Truncated {
                section: PevcapBinarySection::Record
            }))
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn binary_truncation_reports_the_current_final_settings_section() {
        let mut binary = sample_pevcap_capture().to_binary().unwrap();
        binary.pop();
        assert!(matches!(
            PevcapCapture::from_binary(&binary),
            Err(PevcapBinaryError::Truncated {
                section: PevcapBinarySection::SettingsObservationCount,
            })
        ));
        let mut reader = PevcapReader::new(binary.as_slice(), PevcapEncoding::Binary).unwrap();
        loop {
            match reader.next_event() {
                Ok(Some(_)) => {}
                Err(PevcapStreamError::Binary(PevcapBinaryError::Truncated { section })) => {
                    assert_eq!(section, PevcapBinarySection::SettingsObservationCount);
                    break;
                }
                other => panic!("unexpected current stream truncation: {other:?}"),
            }
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_trailing_bytes() {
        let mut binary = sample_pevcap_capture()
            .to_binary()
            .expect("capture serializes");
        binary.push(0xAA);

        let error = PevcapCapture::from_binary(&binary).expect_err("trailing byte should fail");

        assert!(matches!(error, PevcapBinaryError::TrailingBytes { len: 1 }));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_binary_rejects_oversized_bounded_header_data() {
        let mut output = Vec::new();
        output.extend_from_slice(&PEVCAP_MAGIC);
        write_u16_le(&mut output, PEVCAP_VERSION_MAJOR);
        write_u16_le(&mut output, PEVCAP_VERSION_MINOR);
        let header = PevcapHeaderJson {
            wall_clock_start_unix_ms: 1,
            platform_id: "darwin".to_owned(),
            write_limit: None,
            advertised_services: Vec::new(),
            gatt_fingerprints: Vec::new(),
            selected_session_key: None,
            resolved_identity: None,
            resolver_evidence: Vec::new(),
            resolver_warnings: Vec::new(),
            library_version: "0.1.0".to_owned(),
            registry_hash: [0x00; 32],
            annotations: vec!["note".to_owned(); PEVCAP_MAX_ANNOTATIONS + 1],
        };
        let payload = serde_json::to_vec(&header).expect("header serializes");
        write_len_prefixed(&mut output, PevcapBinarySection::Header, &payload)
            .expect("length should fit");
        write_u32_le(&mut output, 0);

        let error = PevcapCapture::from_binary(&output).expect_err("header bounds should fail");

        assert!(matches!(
            error,
            PevcapBinaryError::Header(PevcapHeaderError::TooManyItems {
                field: PevcapHeaderField::Annotations,
                len,
                max: PEVCAP_MAX_ANNOTATIONS
            }) if len == PEVCAP_MAX_ANNOTATIONS + 1
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_codec_dispatches_jsonl_round_trip() {
        let capture = sample_pevcap_capture();

        let encoded = capture
            .encode(PevcapEncoding::Jsonl)
            .expect("JSONL encodes");
        let decoded =
            PevcapCapture::decode(&encoded, PevcapEncoding::Jsonl).expect("JSONL decodes");

        assert_eq!(decoded, capture);
        assert!(encoded.starts_with(br#"{"kind":"header""#));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_codec_dispatches_binary_round_trip() {
        let capture = sample_pevcap_capture();

        let encoded = capture
            .encode(PevcapEncoding::Binary)
            .expect("binary encodes");
        let decoded =
            PevcapCapture::decode(&encoded, PevcapEncoding::Binary).expect("binary decodes");

        assert_eq!(decoded, capture);
        assert!(encoded.starts_with(&PEVCAP_MAGIC));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_codec_rejects_non_utf8_jsonl_bytes() {
        let error = PevcapCapture::decode(&[0xff], PevcapEncoding::Jsonl)
            .expect_err("JSONL input must be UTF-8");

        assert!(matches!(error, PevcapCodecError::Utf8(_)));
    }

    #[cfg(feature = "serde")]
    fn settings_observation() -> CaptureSettingsObservation {
        use crate::{
            CaptureObservationSource, CaptureObservedValue, CaptureResearchProfile,
            CaptureResearchProfileSelection, CaptureSettingObservationValue,
        };
        CaptureSettingsObservation {
            capture_id: "6b20c1f8-c544-49e5-bc20-247647de00b5".into(),
            profile: CaptureResearchProfile {
                profile_id: "nosfet_aero".into(),
                pev_category: Some("euc".into()),
                model: None,
                firmware: Some("future firmware".into()),
                selection: CaptureResearchProfileSelection::Manual,
            },
            observed_at_ms: 5,
            recorded_at_ms: 20,
            source: CaptureObservationSource::WheelDisplay,
            values: vec![
                CaptureSettingObservationValue {
                    setting_id: "pwm_tiltback".into(),
                    value: CaptureObservedValue::Off,
                    unit: Some("%".into()),
                    note: None,
                },
                CaptureSettingObservationValue {
                    setting_id: "display_units".into(),
                    value: CaptureObservedValue::Entered("mph".into()),
                    unit: None,
                    note: Some("wheel display".into()),
                },
                CaptureSettingObservationValue {
                    setting_id: "future_setting".into(),
                    value: CaptureObservedValue::Entered("000.00".into()),
                    unit: Some("unknown".into()),
                    note: None,
                },
            ],
            note: Some("before changing brightness".into()),
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_settings_observations_round_trip_and_skip_without_replay() {
        let mut capture = sample_pevcap_capture();
        let before = settings_observation();
        let mut after = before.clone();
        after.observed_at_ms = 30;
        after.recorded_at_ms = 50;
        after.values[0].value = crate::CaptureObservedValue::Entered("125.00".into());
        capture.settings_observations = vec![before.clone(), after];
        assert_eq!(
            CaptureSettingsObservation::from_jsonl_line(&before.to_jsonl_line().unwrap()).unwrap(),
            before
        );
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture.encode(encoding).unwrap();
            let restored = PevcapCapture::decode(&bytes, encoding).unwrap();
            assert_eq!(restored, capture);
            let mut stream = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            let mut observations = Vec::new();
            while let Some(event) = stream.next_event().unwrap() {
                if let PevcapEvent::SettingsObservation(observation) = event {
                    observations.push(observation);
                }
            }
            assert_eq!(observations, capture.settings_observations);
            let mut records_only = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            let mut records = Vec::new();
            while let Some(record) = records_only.next_record().unwrap() {
                records.push(record);
            }
            assert_eq!(records, capture.records);
            let mut locations_only = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            assert_eq!(locations_only.next_location().unwrap(), None);
        }
    }

    #[cfg(feature = "serde")]
    fn settings_count_fixture(count: usize, encoding: PevcapEncoding) -> Vec<u8> {
        let mut base = sample_pevcap_capture();
        base.version = PevcapFormatVersion { major: 1, minor: 5 };
        base.records.clear();
        let mut bytes = base.encode(encoding).unwrap();
        let mut observation = settings_observation();
        observation.values.truncate(1);
        observation.note = None;
        observation.validate().unwrap();
        match encoding {
            PevcapEncoding::Jsonl => {
                let line = observation.to_jsonl_line().unwrap();
                for _ in 0..count {
                    bytes.extend_from_slice(line.as_bytes());
                    bytes.push(b'\n');
                }
            }
            PevcapEncoding::Binary => {
                // Explicit v1.5 ends with the worksheet count; mutate this empty
                // count directly so an encoder limit cannot mask a decoder test.
                let count_offset = bytes.len() - 4;
                assert_eq!(&bytes[count_offset..], &0_u32.to_le_bytes());
                bytes[count_offset..].copy_from_slice(&u32::try_from(count).unwrap().to_le_bytes());
                let payload = serde_json::to_vec(&observation).unwrap();
                for _ in 0..count {
                    bytes.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
                    bytes.extend_from_slice(&payload);
                }
            }
        }
        bytes
    }

    #[cfg(feature = "serde")]
    #[test]
    fn settings_count_limit_accepts_1024_in_owned_and_streaming_decoders() {
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = settings_count_fixture(1024, encoding);
            let capture = PevcapCapture::decode(&bytes, encoding).unwrap();
            assert_eq!(capture.version, PevcapFormatVersion { major: 1, minor: 5 });
            assert_eq!(capture.settings_observations.len(), 1024);
            let mut reader = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            let mut count = 0;
            while let Some(event) = reader.next_event().unwrap() {
                if let PevcapEvent::SettingsObservation(_) = event {
                    count += 1;
                }
            }
            assert_eq!(count, 1024);
            let mut records = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            assert_eq!(records.next_record().unwrap(), None);
            let mut locations = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            assert_eq!(locations.next_location().unwrap(), None);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn settings_count_limit_rejects_1025_in_owned_decoders() {
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = settings_count_fixture(1025, encoding);
            assert!(
                matches!(
                    PevcapCapture::decode(&bytes, encoding),
                    Err(
                        PevcapCodecError::Jsonl(PevcapJsonlError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        )) | PevcapCodecError::Binary(PevcapBinaryError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        ))
                    )
                ),
                "{encoding:?} must reject excess worksheet count"
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn settings_count_limit_rejects_1025_in_event_streams() {
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = settings_count_fixture(1025, encoding);
            let mut reader = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            loop {
                match reader.next_event() {
                    Ok(Some(_)) => {}
                    Err(
                        PevcapStreamError::Jsonl(PevcapJsonlError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge,
                        ))
                        | PevcapStreamError::Binary(PevcapBinaryError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge,
                        )),
                    ) => break,
                    other => {
                        panic!("unexpected {encoding:?} excess-count stream outcome: {other:?}")
                    }
                }
            }
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn settings_count_limit_cannot_be_bypassed_by_record_or_location_filters() {
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = settings_count_fixture(1025, encoding);
            let mut records = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            assert!(
                matches!(
                    records.next_record(),
                    Err(
                        PevcapStreamError::Jsonl(PevcapJsonlError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        )) | PevcapStreamError::Binary(PevcapBinaryError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        ))
                    )
                ),
                "record filter must still enforce {encoding:?} count limit"
            );
            let mut locations = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            assert!(
                matches!(
                    locations.next_location(),
                    Err(
                        PevcapStreamError::Jsonl(PevcapJsonlError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        )) | PevcapStreamError::Binary(PevcapBinaryError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        ))
                    )
                ),
                "location filter must still enforce {encoding:?} count limit"
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn settings_count_limit_matches_owned_encoder_admission() {
        let mut capture = sample_pevcap_capture();
        capture.version = PevcapFormatVersion { major: 1, minor: 5 };
        let mut observation = settings_observation();
        observation.values.truncate(1);
        observation.note = None;
        observation.validate().unwrap();
        capture.settings_observations = vec![observation.clone(); 1024];
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            assert!(
                capture.encode(encoding).is_ok(),
                "{encoding:?} must encode the supported count"
            );
        }
        capture.settings_observations.push(observation);
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            assert!(
                matches!(
                    capture.encode(encoding),
                    Err(
                        PevcapCodecError::Jsonl(PevcapJsonlError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        )) | PevcapCodecError::Binary(PevcapBinaryError::SettingsObservation(
                            CaptureSettingsObservationError::TooLarge
                        ))
                    )
                ),
                "{encoding:?} must not emit a capture over the readable count limit"
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_location_filter_retains_source_timestamp_normalization() {
        let mut capture = sample_pevcap_capture();
        capture.locations.push(
            PevcapLocationSample::from_raw_observation(
                ms(10),
                PevcapPhoneLocation {
                    wall_clock_unix_ms: 0,
                    latitude_degrees: 39.7,
                    longitude_degrees: -104.9,
                    altitude_meters: 1600.0,
                    horizontal_accuracy_meters: None,
                    vertical_accuracy_meters: None,
                    speed_meters_per_second: None,
                    speed_accuracy_meters_per_second: None,
                    course_degrees: None,
                    course_accuracy_degrees: None,
                },
                None,
                None,
            )
            .with_source_timestamp_unix_seconds(Some(1_700_000_000.5)),
        );
        capture.settings_observations.push(settings_observation());
        for encoding in [PevcapEncoding::Jsonl, PevcapEncoding::Binary] {
            let bytes = capture.encode(encoding).unwrap();
            let mut reader = PevcapReader::new(bytes.as_slice(), encoding).unwrap();
            let location = reader.next_location().unwrap().unwrap();
            assert_eq!(location.location.wall_clock_unix_ms, 1_700_000_000_500);
            assert_eq!(
                location.source_timestamp_unix_seconds,
                Some(1_700_000_000.5)
            );
            assert_eq!(reader.next_location().unwrap(), None);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_jsonl_keeps_settings_observation_between_transport_records() {
        let capture = sample_pevcap_capture();
        let observation = settings_observation();
        let lines = [
            capture.header.to_jsonl_line().unwrap(),
            capture.records[0].to_jsonl_line().unwrap(),
            observation.to_jsonl_line().unwrap(),
            capture.records[1].to_jsonl_line().unwrap(),
        ];
        let input = lines.join("\n");
        let mut reader = PevcapReader::new(input.as_bytes(), PevcapEncoding::Jsonl).unwrap();
        assert!(matches!(
            reader.next_event().unwrap(),
            Some(PevcapEvent::Record(_))
        ));
        assert_eq!(
            reader.next_event().unwrap(),
            Some(PevcapEvent::SettingsObservation(observation))
        );
        assert!(matches!(
            reader.next_event().unwrap(),
            Some(PevcapEvent::Record(_))
        ));
        assert_eq!(reader.next_event().unwrap(), None);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_current_format_rejects_every_prior_container_version() {
        let capture = sample_pevcap_capture();
        for minor in 0..=4 {
            let version = PevcapFormatVersion { major: 1, minor };
            let mut unsupported = capture.clone();
            unsupported.version = version;
            assert!(matches!(
                unsupported.to_jsonl(),
                Err(PevcapJsonlError::UnsupportedVersion { .. })
            ));
            assert!(matches!(
                unsupported.to_binary(),
                Err(PevcapBinaryError::UnsupportedVersion { .. })
            ));
            let jsonl = capture.to_jsonl().unwrap().replacen(
                &format!("\"minor\":{PEVCAP_VERSION_MINOR}"),
                &format!("\"minor\":{minor}"),
                1,
            );
            assert!(matches!(PevcapCapture::from_jsonl(&jsonl),
                Err(PevcapJsonlError::UnsupportedVersion { version: actual, .. })
                    if actual == version));
            assert!(
                matches!(PevcapReader::new(Cursor::new(jsonl), PevcapEncoding::Jsonl),
                Err(PevcapStreamError::Jsonl(PevcapJsonlError::UnsupportedVersion { version: actual, .. }))
                    if actual == version)
            );
            let mut binary = capture.to_binary().unwrap();
            binary[10..12].copy_from_slice(&minor.to_le_bytes());
            assert!(matches!(PevcapCapture::from_binary(&binary),
                Err(PevcapBinaryError::UnsupportedVersion { version: actual }) if actual == version));
            assert!(
                matches!(PevcapReader::new(Cursor::new(binary), PevcapEncoding::Binary),
                Err(PevcapStreamError::Binary(PevcapBinaryError::UnsupportedVersion { version: actual }))
                    if actual == version)
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_current_format_rejects_embedded_music_even_when_null() {
        let capture = sample_pevcap_capture();
        let header = capture.header.to_jsonl_line().unwrap();
        for music in [
            serde_json::Value::Null,
            serde_json::json!({
                "provider": "spotify", "track_id": "forbidden-item", "monotonic_at_ms": 9,
                "wall_clock_unix_ms": 1_725_000_123_465_u64,
                "clock_uncertainty_milliseconds": 0, "ride_sequence": null,
            }),
        ] {
            let mut record =
                serde_json::to_value(PevcapRecordJson::from(&capture.records[1])).unwrap();
            record["music"] = music;
            let input = format!(
                "{header}\n{}\n",
                serde_json::json!({"kind": "record", "record": record})
            );
            assert!(matches!(
                PevcapCapture::from_jsonl(&input),
                Err(PevcapJsonlError::Record {
                    source: PevcapRecordError::UnexpectedMusic,
                    ..
                })
            ));
            let mut reader = PevcapReader::new(Cursor::new(input), PevcapEncoding::Jsonl).unwrap();
            assert!(matches!(
                reader.next_event(),
                Err(PevcapStreamError::Jsonl(PevcapJsonlError::Record {
                    source: PevcapRecordError::UnexpectedMusic,
                    ..
                }))
            ));
        }
    }

    #[cfg(feature = "serde")]
    fn independently_framed_current_binary(record: &[u8]) -> Vec<u8> {
        let header = br#"{"wall_clock_start_unix_ms":1,"platform_id":"current-fixture","write_limit":null,"advertised_services":[],"gatt_fingerprints":[],"selected_session_key":null,"resolved_identity":null,"resolver_evidence":[],"resolver_warnings":[],"library_version":"fixture","registry_hash":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"annotations":[]}"#;
        let mut bytes = b"PEVCAP\0\0\x01\x00\x05\x00".to_vec();
        bytes.extend_from_slice(&u32::try_from(header.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(header);
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(record.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(record);
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        bytes
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_current_binary_layout_has_no_music_section_and_rejects_extra_count() {
        let record = br#"{"monotonic_ms":7,"direction":"LinkDown","characteristic":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"service":null,"write_mode":null,"bytes":[]}"#;
        let mut binary = independently_framed_current_binary(record);
        let expected = PevcapRecord::link_down(ms(7));
        let capture = PevcapCapture::from_binary(&binary).unwrap();
        assert_eq!(capture.records.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(capture.version, PevcapFormatVersion { major: 1, minor: 5 });
        assert_eq!(capture.to_binary().unwrap(), binary);
        let mut reader = PevcapReader::new(binary.as_slice(), PevcapEncoding::Binary).unwrap();
        assert_eq!(reader.next_record().unwrap(), Some(expected.clone()));
        assert_eq!(reader.next_record().unwrap(), None);
        binary.extend_from_slice(&0_u32.to_le_bytes());
        assert!(matches!(
            PevcapCapture::from_binary(&binary),
            Err(PevcapBinaryError::TrailingBytes { len: 4 })
        ));
        let mut reader = PevcapReader::new(binary.as_slice(), PevcapEncoding::Binary).unwrap();
        assert_eq!(reader.next_record().unwrap(), Some(expected));
        assert!(matches!(
            reader.next_record(),
            Err(PevcapStreamError::Binary(
                PevcapBinaryError::TrailingBytes { len: 4 }
            ))
        ));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_current_binary_rejects_reserved_music_field_even_null() {
        let capture = sample_pevcap_capture();
        for music in [
            serde_json::Value::Null,
            serde_json::json!({"track_id": "private"}),
        ] {
            let mut record =
                serde_json::to_value(PevcapRecordJson::from(&capture.records[1])).unwrap();
            record["music"] = music;
            let payload = serde_json::to_vec(&record).unwrap();
            let binary = independently_framed_current_binary(&payload);
            assert!(matches!(
                PevcapCapture::from_binary(&binary),
                Err(PevcapBinaryError::Record(
                    PevcapRecordError::UnexpectedMusic
                ))
            ));
            let mut reader = PevcapReader::new(binary.as_slice(), PevcapEncoding::Binary).unwrap();
            assert!(matches!(
                reader.next_event(),
                Err(PevcapStreamError::Binary(PevcapBinaryError::Record(
                    PevcapRecordError::UnexpectedMusic
                )))
            ));
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_current_format_rejects_the_music_event_tag() {
        let header = sample_pevcap_capture().header.to_jsonl_line().unwrap();
        let jsonl = format!("{header}\n{{\"kind\":\"music\",\"music\":null}}\n");
        assert!(matches!(
            PevcapCapture::from_jsonl(&jsonl),
            Err(PevcapJsonlError::Deserialize { .. })
        ));
        let mut reader = PevcapReader::new(jsonl.as_bytes(), PevcapEncoding::Jsonl).unwrap();
        assert!(matches!(
            reader.next_event(),
            Err(PevcapStreamError::Jsonl(
                PevcapJsonlError::Deserialize { .. }
            ))
        ));
    }

    #[cfg(feature = "serde")]
    fn sample_pevcap_capture() -> PevcapCapture {
        let service = GattChannel::from_bytes([0xFE; 16]);
        let characteristic = GattChannel::from_bytes([0xE1; 16]);
        let header = PevcapHeader::new(
            wc(1_725_000_123_456),
            "darwin",
            Some(write_len(182)),
            &[service],
            &[GattFingerprint {
                service,
                characteristic,
                roles: GattRoles::empty()
                    .with_write_without_response()
                    .with_notify(),
                verification: VerificationStatus::HardwareVerified,
            }],
            None,
            Some(PevcapResolvedIdentity {
                protocol_family: Some(ProtocolFamily::BegodeGotway),
                model: Some(VerifiedValue {
                    value: "Begode Falcon".to_owned(),
                    verification: VerificationStatus::Inferred,
                }),
                firmware: None,
            }),
            "0.1.0",
            [0x42; 32],
            &["identity_confidence=Model", "battery=84v"],
        )
        .expect("header should validate");
        PevcapCapture::new(
            header,
            vec![
                PevcapRecord::outbound_write(
                    ms(7),
                    characteristic,
                    WriteMode::WithoutResponse,
                    Bytes::from_static(b"N"),
                ),
                PevcapRecord::inbound_notification(
                    ms(9),
                    characteristic,
                    service,
                    Bytes::from_static(b"NAME=Falcon"),
                ),
            ],
        )
    }

    #[cfg(feature = "serde")]
    #[test]
    fn pevcap_header_round_trips_catalog_protocol_family_slugs() {
        for slug in [
            "kingsong",
            "jbd-bms",
            "zydtech-epf1",
            "shimano-steps",
            "stark-varg",
        ] {
            let family = ProtocolFamily::Catalog(
                crate::ProtocolId::from_known_slug(slug).expect("registered catalog slug"),
            );
            let header = PevcapHeader::new(
                WallClockUnixTimestamp::from_milliseconds(1_700_000_000_000),
                "test-host",
                None,
                &[],
                &[],
                None,
                Some(PevcapResolvedIdentity {
                    protocol_family: Some(family),
                    model: None,
                    firmware: None,
                }),
                "0.1.0",
                [0_u8; 32],
                &[],
            )
            .expect("build pevcap header");
            let mut jsonl = header.to_jsonl_line().expect("serialize pevcap header");
            assert!(jsonl.contains(slug));
            jsonl.push('\n');
            let reader = PevcapReader::new(Cursor::new(jsonl.into_bytes()), PevcapEncoding::Jsonl)
                .expect("read pevcap header");
            assert_eq!(
                reader
                    .header()
                    .resolved_identity
                    .as_ref()
                    .and_then(|identity| identity.protocol_family),
                Some(family)
            );
        }
    }
}
