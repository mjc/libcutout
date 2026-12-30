use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use cutout_btle::{ConnectionTarget, MaxReconnectLinks};
use cutout_core::{CaptureDistribution, CaptureEvidence, CapturePrivacy, CaptureSessionLabel};
use uuid::Uuid;

const DEFAULT_SCAN_SECONDS: u64 = 5;
const CLI_LONG_ABOUT: &str = "\
Cutout is a cautious Bluetooth Low Energy utility for inspecting nearby PEV
controllers and collecting Aero/Veteran-family protocol evidence.

The CLI currently focuses on discovery, endpoint inspection, and fixture
capture. The explicitly confirmed `aero-write` command is the only mutating
path and requires a stationary safety confirmation.";
const CLI_AFTER_LONG_HELP: &str = "\
Examples:
  cutout scan --seconds 10
  cutout connect --id <platform-id> --profile aero
  cutout connect --address AA:BB:CC:DD:EE:FF --seconds 8 --profile aero
  cutout subscribe-raw --name-contains NF2557 --characteristic 0000ffe1-0000-1000-8000-00805f9b34fb
  cutout capture --id <platform-id> --seconds 20 --profile aero
  cutout pevcap convert --input session.pevcap.jsonl --input-format jsonl --output session.pevcap --output-format binary
  cutout validation
  cutout vesc-probe --name-contains \"VESC BLE UART\"
  cutout aero-write --id <platform-id> --profile aero --setting headlight --value off --confirm-stationary
  cutout dashboard --demo --device \"Aero NF2557\"

Target selection:
  --address matches the Bluetooth address reported by the platform.
  --name-contains matches a case-sensitive substring of the advertised name.
  When neither target filter is supplied, the first matching peripheral from
  the scan results is used.";
const SCAN_LONG_ABOUT: &str = "\
Scan for nearby Bluetooth Low Energy peripherals and print one observation per
line. Output includes the platform identifier or address, advertised name,
RSSI when available, advertised service UUIDs, manufacturer-data summaries,
and candidate family hints. Names and advertised services are hints only, not
final device identification.";
const CONNECT_LONG_ABOUT: &str = "\
Scan for a peripheral, connect to it, discover its GATT services, and print a
summary of the discovered service/characteristic tree.

If writable and notification-capable endpoints are discovered, Cutout also
runs a read-only probe session against the selected endpoints and prints bridge
counters. Live connect requires an explicit protocol profile (`--profile aero`
or `--profile falcon`); advertised names never select a protocol. Add --probe
settings to request the protocol settings readback.";
const SUBSCRIBE_RAW_LONG_ABOUT: &str = "\
Scan for a peripheral, connect, discover GATT, subscribe to a notify/indicate
characteristic, and print raw notification chunks with timestamps.

This command is protocol-agnostic. Use --characteristic to select a specific
notify/indicate characteristic UUID; otherwise the first notify-capable
characteristic in the discovered GATT tree is used.";
const CAPTURE_LONG_ABOUT: &str = "\
Connect to a selected read-only protocol profile and print capture records
suitable for fixture work. Records include link metadata, subscribe/write
actions, inbound notifications, provisional write bytes, and bridge counters.
Live capture requires an explicit protocol profile (`--profile aero` or
`--profile falcon`); advertised names never select a protocol.

Capture output may include device identifiers and raw notification payloads.
Review it before sharing logs publicly.";
const VALIDATION_LONG_ABOUT: &str = "\
Print a generated hardware validation matrix for the registry and capture
notes Cutout already knows about. The matrix shows device families, firmware
versions, capture IDs, tested fields, inferred fields, unverified fields,
controls, and acceptance status.";
const PEVCAP_LONG_ABOUT: &str = "\
Work with PEVCAP capture files without connecting to Bluetooth hardware.

PEVCAP JSONL is the review-friendly line-oriented representation. PEVCAP
binary is the compact framed container used for storage and replay tooling.";
const PEVCAP_CONVERT_LONG_ABOUT: &str = "\
Convert a PEVCAP capture between JSONL and binary container formats.

The command decodes the input through the canonical cutout-core PEVCAP model
before writing the output, so malformed magic, unsupported versions, truncated
records, and header bound violations fail before a converted file is written.";
const PEVCAP_REPLAY_LONG_ABOUT: &str = "\
Replay a PEVCAP capture into a selected read-only protocol session without
connecting to Bluetooth hardware.

By default the command auto-selects the replay profile from persisted PEVCAP
identity metadata. Use --profile to override that metadata for verification.
The selected model supplies its battery configuration, as it does for live use.
Replay does not modify captured identity or battery evidence.
Use --diagnostics-jsonl to emit stable diagnostic snapshot records for replay
tooling.";
const PEVCAP_IMPORT_LONG_ABOUT: &str = "\
Preflight a PEVCAP capture against Rust-owned ride history storage.

Without --confirm, this command only reports bounded facts and never commits
an import.
Pass --confirm after reviewing the preview to copy and commit the capture.";
const DASHBOARD_LONG_ABOUT: &str = "\
Open a read-only Ratatui dashboard backed by the Termina terminal backend.
The dashboard is intended as a live inspection surface for discovery, device
selection, telemetry samples, and recent events while the profile model grows.
Use --demo for fixture-backed data. Without --demo, --device selects a live
Bluetooth target by advertised name substring and `--profile aero` or
`--profile falcon` selects the protocol session after connection. The name is
never used as protocol identity.

This command does not modify the device. It is a visualization and monitoring
surface for the data Cutout already knows how to collect.";
const VESC_PROBE_LONG_ABOUT: &str = "\
Connect to a VESC BLE UART / Nordic UART target and run the shortest read-only
probe path. The command bypasses model auto-selection, uses the private VESC
codec backed by the external vesc crate for firmware and values requests, and
prints the decoded session summary. Refloat package probes use the VESC custom
app data path and stay read-only.

No actuator commands are exposed.";
const AERO_WRITE_LONG_ABOUT: &str = "\
Issue one typed, stationary-gated NOSFET Aero settings write after connecting
to a selected peripheral. The target is selected by its platform identifier or
Bluetooth address; advertised names are never used for protocol identity.

This command requires --confirm-stationary and is limited to the capture-backed
Aero settings surface. Before emitting the setting write it requests firmware,
telemetry, and settings readbacks; it refuses without timestamped speed at or
below the model's stationary-write limit and refuses while charging.";

/// Parsed command-line arguments for the `cutout` binary.
#[derive(Debug, Parser)]
#[command(
    name = "cutout",
    about = "Inspect and capture read-only BTLE data from supported PEVs",
    long_about = CLI_LONG_ABOUT,
    after_long_help = CLI_AFTER_LONG_HELP
)]
pub struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand, PartialEq, Eq)]
pub(crate) enum Command {
    /// List nearby BLE peripherals.
    #[command(long_about = SCAN_LONG_ABOUT)]
    Scan(ScanArgs),

    /// Inspect GATT services on a selected peripheral.
    #[command(long_about = CONNECT_LONG_ABOUT)]
    Connect(TargetedScanArgs),

    /// Subscribe to a raw notify/indicate characteristic.
    #[command(long_about = SUBSCRIBE_RAW_LONG_ABOUT)]
    SubscribeRaw(RawSubscribeArgs),

    /// Capture read-only protocol evidence.
    #[command(long_about = CAPTURE_LONG_ABOUT)]
    Capture(CaptureArgs),

    /// Print the generated hardware validation matrix.
    #[command(long_about = VALIDATION_LONG_ABOUT)]
    Validation,

    /// Work with PEVCAP capture files.
    #[command(long_about = PEVCAP_LONG_ABOUT)]
    Pevcap(PevcapArgs),

    /// Open the interactive read-only dashboard.
    #[command(long_about = DASHBOARD_LONG_ABOUT)]
    Dashboard(DashboardArgs),

    /// Probe a VESC BLE UART target directly.
    #[command(long_about = VESC_PROBE_LONG_ABOUT)]
    VescProbe(VescProbeArgs),

    /// Issue one typed, stationary-gated NOSFET Aero settings write.
    #[command(name = "aero-write", long_about = AERO_WRITE_LONG_ABOUT)]
    AeroWrite(AeroWriteArgs),
}

impl Cli {
    #[must_use]
    pub fn is_dashboard_mode(&self) -> bool {
        match self.command {
            Command::Dashboard(_) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Args, PartialEq, Eq)]
pub(crate) struct ScanArgs {
    /// Seconds to listen for advertisements before continuing.
    #[arg(long, value_name = "SECONDS", default_value_t = DEFAULT_SCAN_SECONDS)]
    pub(crate) seconds: u64,
}

impl ScanArgs {
    pub(crate) const fn seconds(self) -> u64 {
        self.seconds
    }
}

fn parse_max_reconnect_links(value: &str) -> Result<MaxReconnectLinks, std::num::ParseIntError> {
    value.parse().map(MaxReconnectLinks::at_least_one)
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct TargetedScanArgs {
    #[command(flatten)]
    pub(crate) target: TargetArgs,

    #[command(flatten)]
    pub(crate) scan: ScanArgs,

    /// Protocol profile to run after connecting. Live connect and capture
    /// require an explicit `aero` or `falcon` value; `auto` is retained for
    /// commands that can resolve identity from protocol evidence.
    #[arg(long, value_enum, default_value_t = SessionProfile::Auto)]
    pub(crate) profile: SessionProfile,

    /// Explicit read-only probe command to issue after subscribing.
    #[arg(long = "probe", value_enum)]
    pub(crate) probes: Vec<ReadProbe>,

    /// Emit aggregate session diagnostics as JSONL records.
    #[arg(long = "diagnostics-jsonl")]
    pub(crate) diagnostics_jsonl: bool,

    /// Emit read-only response DTOs as JSONL records.
    #[arg(long = "read-only-jsonl")]
    pub(crate) read_only_jsonl: bool,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct VescProbeArgs {
    #[command(flatten)]
    pub(crate) target: TargetArgs,

    #[command(flatten)]
    pub(crate) scan: ScanArgs,

    /// Explicit VESC read-only probe to issue after subscribing.
    #[arg(long = "probe", value_enum)]
    pub(crate) probes: Vec<VescProbe>,

    /// Emit aggregate session diagnostics as JSONL records.
    #[arg(long = "diagnostics-jsonl")]
    pub(crate) diagnostics_jsonl: bool,

    /// Emit read-only response DTOs as JSONL records.
    #[arg(long = "read-only-jsonl")]
    pub(crate) read_only_jsonl: bool,

    /// Emit raw notification bytes as JSONL records.
    #[arg(long = "raw-notifications-jsonl")]
    pub(crate) raw_notifications_jsonl: bool,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct AeroWriteArgs {
    #[command(flatten)]
    pub(crate) target: TargetArgs,

    #[command(flatten)]
    pub(crate) scan: ScanArgs,

    /// Explicitly selected protocol profile; `auto` is refused for writes.
    #[arg(long, value_enum, default_value_t = SessionProfile::Auto)]
    pub(crate) profile: SessionProfile,

    /// Typed Aero setting to change.
    #[arg(long, value_enum)]
    pub(crate) setting: AeroSetting,

    /// Typed value for the selected setting (`reset` for trip-reset).
    #[arg(long, value_name = "VALUE")]
    pub(crate) value: String,

    /// Confirm the wheel is powered on and stationary before issuing the write.
    #[arg(long)]
    pub(crate) confirm_stationary: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum AeroSetting {
    Headlight,
    HighBeam,
    #[value(alias = "md")]
    PedalHardness,
    #[value(alias = "t")]
    RidingMode,
    #[value(alias = "tlt")]
    TiltbackSpeed,
    #[value(alias = "pwt")]
    Pwm,
    #[value(alias = "alm")]
    AlarmSpeed,
    #[value(alias = "ang")]
    Angle,
    #[value(alias = "cal", alias = "calibration")]
    GyroCalibration,
    #[value(alias = "brake-alarm")]
    BrakeOverpressureAlarm,
    #[value(alias = "j")]
    DisplayBacklight,
    #[value(alias = "f")]
    BeeperVolume,
    #[value(alias = "l")]
    DynamicAssist,
    #[value(alias = "q")]
    PedalDipCompensation,
    #[value(alias = "o")]
    LateralTiltLimit,
    #[value(alias = "x")]
    VoltageCorrection,
    #[value(alias = "mxv")]
    MaxChargeVoltageRaw,
    #[value(alias = "units", alias = "k")]
    WheelUnits,
    #[value(alias = "n")]
    HighSpeedMode,
    #[value(alias = "p")]
    LowBatteryMode,
    #[value(alias = "w", alias = "transportation-mode")]
    TransportMode,
    TripReset,
}

impl VescProbeArgs {
    pub(crate) fn into_target(self) -> ConnectionTarget {
        self.target.into()
    }

    pub(crate) const fn seconds(&self) -> u64 {
        self.scan.seconds()
    }

    pub(crate) fn probes(&self) -> &[VescProbe] {
        &self.probes
    }

    pub(crate) const fn diagnostics_jsonl(&self) -> bool {
        self.diagnostics_jsonl
    }

    pub(crate) const fn read_only_jsonl(&self) -> bool {
        self.read_only_jsonl
    }

    pub(crate) const fn raw_notifications_jsonl(&self) -> bool {
        self.raw_notifications_jsonl
    }
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct CaptureArgs {
    #[command(flatten)]
    pub(crate) target: TargetedScanArgs,

    /// Maximum connected-link attempts for reconnect capture.
    #[arg(
        long = "reconnect-attempts",
        value_name = "COUNT",
        default_value = "1",
        value_parser = parse_max_reconnect_links
    )]
    pub(crate) reconnect_attempts: MaxReconnectLinks,

    /// Standard capture scenario label stored in PEVCAP metadata.
    #[arg(long = "capture-label", value_enum)]
    pub(crate) capture_label: Option<CaptureLabelArg>,

    /// Capture privacy marker stored in PEVCAP metadata.
    #[arg(long = "capture-privacy", value_enum)]
    pub(crate) capture_privacy: Option<CapturePrivacyArg>,

    /// Capture evidence marker stored in PEVCAP metadata.
    #[arg(long = "capture-evidence", value_enum)]
    pub(crate) capture_evidence: Option<CaptureEvidenceArg>,

    /// Capture redistribution marker stored in PEVCAP metadata.
    #[arg(long = "capture-distribution", value_enum)]
    pub(crate) capture_distribution: Option<CaptureDistributionArg>,

    /// Optional PEVCAP output path for the captured session.
    #[arg(long = "pevcap-output", value_name = "PATH")]
    pub(crate) pevcap_output: Option<PathBuf>,

    /// PEVCAP output format when --pevcap-output is supplied.
    #[arg(long = "pevcap-format", value_enum, default_value_t = PevcapFormat::Jsonl)]
    pub(crate) pevcap_format: PevcapFormat,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub(crate) enum CaptureLabelArg {
    PoweredOnStationary,
    RollingForward,
    RollingBackward,
    LiftedWheel,
    Charging,
    HeadlightToggled,
    Horn,
    RideModeChange,
    AlarmChange,
    BmsScreen,
    DisconnectReconnect,
    PowerCycle,
}

impl From<CaptureLabelArg> for CaptureSessionLabel {
    fn from(value: CaptureLabelArg) -> Self {
        match value {
            CaptureLabelArg::PoweredOnStationary => Self::PoweredOnStationary,
            CaptureLabelArg::RollingForward => Self::RollingForward,
            CaptureLabelArg::RollingBackward => Self::RollingBackward,
            CaptureLabelArg::LiftedWheel => Self::LiftedWheel,
            CaptureLabelArg::Charging => Self::Charging,
            CaptureLabelArg::HeadlightToggled => Self::HeadlightToggled,
            CaptureLabelArg::Horn => Self::Horn,
            CaptureLabelArg::RideModeChange => Self::RideModeChange,
            CaptureLabelArg::AlarmChange => Self::AlarmChange,
            CaptureLabelArg::BmsScreen => Self::BmsScreen,
            CaptureLabelArg::DisconnectReconnect => Self::DisconnectReconnect,
            CaptureLabelArg::PowerCycle => Self::PowerCycle,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub(crate) enum CapturePrivacyArg {
    Private,
    Redacted,
}

impl From<CapturePrivacyArg> for CapturePrivacy {
    fn from(value: CapturePrivacyArg) -> Self {
        match value {
            CapturePrivacyArg::Private => Self::Private,
            CapturePrivacyArg::Redacted => Self::Redacted,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub(crate) enum CaptureEvidenceArg {
    HardwareTested,
    Inferred,
    Unverified,
}

impl From<CaptureEvidenceArg> for CaptureEvidence {
    fn from(value: CaptureEvidenceArg) -> Self {
        match value {
            CaptureEvidenceArg::HardwareTested => Self::HardwareTested,
            CaptureEvidenceArg::Inferred => Self::Inferred,
            CaptureEvidenceArg::Unverified => Self::Unverified,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub(crate) enum CaptureDistributionArg {
    Redistributable,
}

impl From<CaptureDistributionArg> for CaptureDistribution {
    fn from(value: CaptureDistributionArg) -> Self {
        match value {
            CaptureDistributionArg::Redistributable => Self::Redistributable,
        }
    }
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct RawSubscribeArgs {
    #[command(flatten)]
    pub(crate) target: TargetArgs,

    #[command(flatten)]
    pub(crate) scan: ScanArgs,

    /// Notify/indicate characteristic UUID to subscribe to.
    #[arg(long, value_name = "UUID")]
    pub(crate) characteristic: Option<Uuid>,

    /// Standard capture scenario label stored in PEVCAP metadata.
    #[arg(long = "capture-label", value_enum)]
    pub(crate) capture_label: Option<CaptureLabelArg>,

    /// Capture privacy marker stored in PEVCAP metadata.
    #[arg(long = "capture-privacy", value_enum)]
    pub(crate) capture_privacy: Option<CapturePrivacyArg>,

    /// Capture evidence marker stored in PEVCAP metadata.
    #[arg(long = "capture-evidence", value_enum)]
    pub(crate) capture_evidence: Option<CaptureEvidenceArg>,

    /// Capture redistribution marker stored in PEVCAP metadata.
    #[arg(long = "capture-distribution", value_enum)]
    pub(crate) capture_distribution: Option<CaptureDistributionArg>,

    /// Optional PEVCAP output path for the raw notification capture.
    #[arg(long = "pevcap-output", value_name = "PATH")]
    pub(crate) pevcap_output: Option<PathBuf>,

    /// PEVCAP output format when --pevcap-output is supplied.
    #[arg(long = "pevcap-format", value_enum, default_value_t = PevcapFormat::Jsonl)]
    pub(crate) pevcap_format: PevcapFormat,
}

impl RawSubscribeArgs {
    pub(crate) const fn seconds(&self) -> u64 {
        self.scan.seconds()
    }
}

impl TargetedScanArgs {
    pub(crate) fn into_target(self) -> ConnectionTarget {
        self.target.into()
    }

    pub(crate) const fn seconds(&self) -> u64 {
        self.scan.seconds()
    }

    pub(crate) const fn profile(&self) -> SessionProfile {
        self.profile
    }

    pub(crate) fn probes(&self) -> &[ReadProbe] {
        &self.probes
    }

    pub(crate) const fn diagnostics_jsonl(&self) -> bool {
        self.diagnostics_jsonl
    }

    pub(crate) const fn read_only_jsonl(&self) -> bool {
        self.read_only_jsonl
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub(crate) enum SessionProfile {
    #[default]
    Auto,
    Aero,
    Falcon,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum ReadProbe {
    Identity,
    Firmware,
    Telemetry,
    Battery,
    Settings,
    Diagnostics,
    FaultHistory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum VescProbe {
    Firmware,
    Telemetry,
    Diagnostics,
    RefloatInfo,
    RefloatRealtimeIds,
    RefloatRealtime,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct PevcapArgs {
    #[command(subcommand)]
    pub(crate) command: PevcapCommand,
}

#[derive(Clone, Debug, Subcommand, PartialEq, Eq)]
pub(crate) enum PevcapCommand {
    /// Convert a capture between JSONL and binary PEVCAP formats.
    #[command(long_about = PEVCAP_CONVERT_LONG_ABOUT)]
    Convert(PevcapConvertArgs),

    /// Preflight and optionally import a capture into Rust-owned ride history.
    #[command(long_about = PEVCAP_IMPORT_LONG_ABOUT)]
    Import(PevcapImportArgs),

    /// Replay a capture through a selected read-only session.
    #[command(long_about = PEVCAP_REPLAY_LONG_ABOUT)]
    Replay(PevcapReplayArgs),
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct PevcapConvertArgs {
    /// Input capture path.
    #[arg(long, value_name = "PATH")]
    pub(crate) input: PathBuf,

    /// Input capture format.
    #[arg(long = "input-format", value_enum)]
    pub(crate) input_format: PevcapFormat,

    /// Output capture path.
    #[arg(long, value_name = "PATH")]
    pub(crate) output: PathBuf,

    /// Output capture format.
    #[arg(long = "output-format", value_enum)]
    pub(crate) output_format: PevcapFormat,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct PevcapImportArgs {
    /// SQLite database path.
    #[arg(long, value_name = "PATH")]
    pub(crate) database: PathBuf,

    /// Input capture path.
    #[arg(long, value_name = "PATH")]
    pub(crate) input: PathBuf,

    /// Input capture format.
    #[arg(long = "input-format", value_enum)]
    pub(crate) input_format: PevcapFormat,

    /// Commit the reviewed preview instead of only printing it.
    #[arg(long)]
    pub(crate) confirm: bool,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct PevcapReplayArgs {
    /// Input capture path.
    #[arg(long, value_name = "PATH")]
    pub(crate) input: PathBuf,

    /// Input capture format.
    #[arg(long = "input-format", value_enum)]
    pub(crate) input_format: PevcapFormat,

    /// Read-only protocol profile used for replay.
    #[arg(long, value_enum, default_value_t = PevcapReplayProfile::Auto)]
    pub(crate) profile: PevcapReplayProfile,

    /// Emit diagnostic snapshots as JSONL records after the replay summary.
    #[arg(long = "diagnostics-jsonl")]
    pub(crate) diagnostics_jsonl: bool,

    /// Emit read-only response DTOs as JSONL records after the replay summary.
    #[arg(long = "read-only-jsonl")]
    pub(crate) read_only_jsonl: bool,
    /// Offline geometry override; preserves original captured profiles and has no live effect.
    #[arg(long, value_name = "DIAMETER_MM/POLE_PAIRS/REDUCTION", value_parser = parse_vesc_replay_drivetrain)]
    pub(crate) vesc_drivetrain: Option<cutout_core::VescDrivetrain>,
}

fn parse_vesc_replay_drivetrain(raw: &str) -> Result<cutout_core::VescDrivetrain, String> {
    let parts: Vec<_> = raw.split('/').collect();
    match parts.as_slice() {
        [diameter, pairs, ratio] => cutout_core::VescDrivetrain::parse(diameter, pairs, ratio)
            .map_err(|error| error.to_string()),
        _ => Err("expected DIAMETER_MM/POLE_PAIRS/REDUCTION".to_owned()),
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub(crate) enum PevcapReplayProfile {
    #[default]
    Auto,
    Aero,
    Falcon,
    Vesc,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum PevcapFormat {
    Jsonl,
    Binary,
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct DashboardArgs {
    /// Use checked-in fixture data instead of a live session.
    #[arg(long)]
    pub(crate) demo: bool,

    /// Replay an Aero PEVCAP capture into the dashboard instead of connecting live.
    #[arg(long = "pevcap", value_name = "PATH", conflicts_with = "demo")]
    pub(crate) pevcap: Option<PathBuf>,

    /// PEVCAP input format when --pevcap is supplied.
    #[arg(long = "pevcap-format", value_enum, default_value_t = PevcapFormat::Jsonl)]
    pub(crate) pevcap_format: PevcapFormat,

    /// Live device name substring, or demo device name when used with --demo.
    #[arg(long = "device", value_name = "NAME")]
    pub(crate) device: Option<String>,

    /// Explicit protocol profile required for a live dashboard session.
    #[arg(long, value_enum, default_value_t = SessionProfile::Auto)]
    pub(crate) profile: SessionProfile,

    #[command(flatten)]
    pub(crate) scan: ScanArgs,
}

impl DashboardArgs {
    pub(crate) const fn seconds(&self) -> u64 {
        self.scan.seconds()
    }
}

#[derive(Clone, Debug, Args, PartialEq, Eq)]
pub(crate) struct TargetArgs {
    /// Bluetooth address to select from scan results.
    #[arg(long, value_name = "ADDR")]
    pub(crate) address: Option<String>,

    /// Platform-specific peripheral identifier to select from scan results.
    #[arg(long = "id", value_name = "ID")]
    pub(crate) identifier: Option<String>,

    /// Case-sensitive substring that must appear in the advertised name.
    #[arg(long = "name-contains", value_name = "TEXT")]
    pub(crate) name_contains: Option<String>,
}

impl From<TargetArgs> for ConnectionTarget {
    fn from(target: TargetArgs) -> Self {
        Self {
            address: target.address,
            identifier: target.identifier,
            name_contains: target.name_contains,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use clap::{CommandFactory, Parser, ValueEnum, error::ErrorKind};
    use cutout_btle::MaxReconnectLinks;
    use uuid::Uuid;

    use super::{
        AeroSetting, AeroWriteArgs, CaptureArgs, CaptureDistributionArg, CaptureEvidenceArg,
        CaptureLabelArg, CapturePrivacyArg, Cli, Command, DEFAULT_SCAN_SECONDS, DashboardArgs,
        PevcapArgs, PevcapCommand, PevcapConvertArgs, PevcapFormat, PevcapImportArgs,
        PevcapReplayArgs, PevcapReplayProfile, RawSubscribeArgs, ReadProbe, ScanArgs,
        SessionProfile, TargetArgs, TargetedScanArgs, VescProbe, VescProbeArgs,
    };

    fn assert_contains_all(haystack: &str, needles: &[&str]) {
        for needle in needles {
            assert!(
                haystack.contains(needle),
                "expected help text to contain {needle:?}:\n{haystack}"
            );
        }
    }

    fn long_help_for(subcommand: &str) -> String {
        let mut command = Cli::command();
        command
            .find_subcommand_mut(subcommand)
            .expect("subcommand exists")
            .render_long_help()
            .to_string()
    }

    fn short_help_for(subcommand: &str) -> String {
        let mut command = Cli::command();
        command
            .find_subcommand_mut(subcommand)
            .expect("subcommand exists")
            .render_help()
            .to_string()
    }

    #[test]
    fn clap_metadata_and_command_names_are_stable() {
        let command = Cli::command();
        command.clone().debug_assert();
        let names = command
            .get_subcommands()
            .map(clap::Command::get_name)
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "scan",
                "connect",
                "subscribe-raw",
                "capture",
                "validation",
                "pevcap",
                "dashboard",
                "vesc-probe",
                "aero-write"
            ]
        );
    }

    #[test]
    fn parses_canonical_device_subcommands() {
        let cases = [
            (
                vec!["cutout", "scan"],
                Command::Scan(ScanArgs {
                    seconds: DEFAULT_SCAN_SECONDS,
                }),
            ),
            (
                vec![
                    "cutout",
                    "connect",
                    "--address",
                    "AA:BB:CC:DD:EE:FF",
                    "--name-contains",
                    "Aero",
                    "--seconds",
                    "8",
                ],
                Command::Connect(TargetedScanArgs {
                    target: TargetArgs {
                        address: Some("AA:BB:CC:DD:EE:FF".to_owned()),
                        identifier: None,
                        name_contains: Some("Aero".to_owned()),
                    },
                    scan: ScanArgs { seconds: 8 },
                    profile: SessionProfile::Auto,
                    probes: Vec::new(),
                    diagnostics_jsonl: false,
                    read_only_jsonl: false,
                }),
            ),
            (
                vec![
                    "cutout",
                    "subscribe-raw",
                    "--name-contains",
                    "NF2557",
                    "--seconds",
                    "7",
                    "--characteristic",
                    "0000ffe1-0000-1000-8000-00805f9b34fb",
                ],
                Command::SubscribeRaw(RawSubscribeArgs {
                    target: TargetArgs {
                        address: None,
                        identifier: None,
                        name_contains: Some("NF2557".to_owned()),
                    },
                    scan: ScanArgs { seconds: 7 },
                    characteristic: Some(Uuid::from_u128(
                        0x0000_ffe1_0000_1000_8000_0080_5f9b_34fb,
                    )),
                    capture_label: None,
                    capture_privacy: None,
                    capture_evidence: None,
                    capture_distribution: None,
                    pevcap_output: None,
                    pevcap_format: PevcapFormat::Jsonl,
                }),
            ),
            (
                vec![
                    "cutout",
                    "capture",
                    "--name-contains",
                    "NF2557",
                    "--seconds",
                    "3",
                ],
                Command::Capture(CaptureArgs {
                    target: TargetedScanArgs {
                        target: TargetArgs {
                            address: None,
                            identifier: None,
                            name_contains: Some("NF2557".to_owned()),
                        },
                        scan: ScanArgs { seconds: 3 },
                        profile: SessionProfile::Auto,
                        probes: Vec::new(),
                        diagnostics_jsonl: false,
                        read_only_jsonl: false,
                    },
                    reconnect_attempts: MaxReconnectLinks::at_least_one(1),
                    capture_label: None,
                    capture_privacy: None,
                    capture_evidence: None,
                    capture_distribution: None,
                    pevcap_output: None,
                    pevcap_format: PevcapFormat::Jsonl,
                }),
            ),
        ];

        for (argv, expected) in cases {
            let cli = Cli::try_parse_from(&argv)
                .unwrap_or_else(|error| panic!("failed to parse {argv:?}: {error}"));
            assert_eq!(cli.command, expected, "argv={argv:?}");
        }
    }

    #[test]
    fn parses_canonical_offline_and_probe_subcommands() {
        let cases = [
            (vec!["cutout", "validation"], Command::Validation),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "convert",
                    "--input",
                    "session.pevcap.jsonl",
                    "--input-format",
                    "jsonl",
                    "--output",
                    "session.pevcap",
                    "--output-format",
                    "binary",
                ],
                Command::Pevcap(PevcapArgs {
                    command: PevcapCommand::Convert(PevcapConvertArgs {
                        input: PathBuf::from("session.pevcap.jsonl"),
                        input_format: PevcapFormat::Jsonl,
                        output: PathBuf::from("session.pevcap"),
                        output_format: PevcapFormat::Binary,
                    }),
                }),
            ),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "import",
                    "--database",
                    "rides.sqlite3",
                    "--input",
                    "session.pevcap.jsonl",
                    "--input-format",
                    "jsonl",
                ],
                Command::Pevcap(PevcapArgs {
                    command: PevcapCommand::Import(PevcapImportArgs {
                        database: PathBuf::from("rides.sqlite3"),
                        input: PathBuf::from("session.pevcap.jsonl"),
                        input_format: PevcapFormat::Jsonl,
                        confirm: false,
                    }),
                }),
            ),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "replay",
                    "--input",
                    "session.pevcap",
                    "--input-format",
                    "binary",
                    "--profile",
                    "falcon",
                ],
                Command::Pevcap(PevcapArgs {
                    command: PevcapCommand::Replay(PevcapReplayArgs {
                        input: PathBuf::from("session.pevcap"),
                        input_format: PevcapFormat::Binary,
                        profile: PevcapReplayProfile::Falcon,
                        diagnostics_jsonl: false,
                        read_only_jsonl: false,
                        vesc_drivetrain: None,
                    }),
                }),
            ),
            (
                vec!["cutout", "dashboard"],
                Command::Dashboard(DashboardArgs {
                    demo: false,
                    pevcap: None,
                    pevcap_format: PevcapFormat::Jsonl,
                    device: None,
                    profile: SessionProfile::Auto,
                    scan: ScanArgs {
                        seconds: DEFAULT_SCAN_SECONDS,
                    },
                }),
            ),
        ];
        for (argv, expected) in cases {
            let cli = Cli::try_parse_from(&argv)
                .unwrap_or_else(|error| panic!("failed to parse {argv:?}: {error}"));
            assert_eq!(cli.command, expected, "argv={argv:?}");
        }
    }

    #[test]
    fn parses_canonical_vesc_probe_and_aero_write_subcommands() {
        let cases = [
            (
                vec![
                    "cutout",
                    "vesc-probe",
                    "--name-contains",
                    "VESC BLE UART",
                    "--seconds",
                    "9",
                    "--probe",
                    "firmware",
                    "--probe",
                    "telemetry",
                    "--probe",
                    "refloat-info",
                    "--read-only-jsonl",
                ],
                Command::VescProbe(VescProbeArgs {
                    target: TargetArgs {
                        address: None,
                        identifier: None,
                        name_contains: Some("VESC BLE UART".to_owned()),
                    },
                    scan: ScanArgs { seconds: 9 },
                    probes: vec![
                        VescProbe::Firmware,
                        VescProbe::Telemetry,
                        VescProbe::RefloatInfo,
                    ],
                    diagnostics_jsonl: false,
                    read_only_jsonl: true,
                    raw_notifications_jsonl: false,
                }),
            ),
            (
                vec![
                    "cutout",
                    "aero-write",
                    "--id",
                    "platform-peripheral-id",
                    "--profile",
                    "aero",
                    "--setting",
                    "headlight",
                    "--value",
                    "off",
                    "--confirm-stationary",
                ],
                Command::AeroWrite(AeroWriteArgs {
                    target: TargetArgs {
                        address: None,
                        identifier: Some("platform-peripheral-id".to_owned()),
                        name_contains: None,
                    },
                    scan: ScanArgs {
                        seconds: DEFAULT_SCAN_SECONDS,
                    },
                    profile: SessionProfile::Aero,
                    setting: AeroSetting::Headlight,
                    value: "off".to_owned(),
                    confirm_stationary: true,
                }),
            ),
        ];

        for (argv, expected) in cases {
            let cli = Cli::try_parse_from(&argv)
                .unwrap_or_else(|error| panic!("failed to parse {argv:?}: {error}"));
            assert_eq!(cli.command, expected, "argv={argv:?}");
        }
    }

    fn target_with(
        address: Option<&str>,
        identifier: Option<&str>,
        name_contains: Option<&str>,
    ) -> TargetArgs {
        TargetArgs {
            address: address.map(str::to_owned),
            identifier: identifier.map(str::to_owned),
            name_contains: name_contains.map(str::to_owned),
        }
    }

    #[test]
    fn parses_scan_and_connect_flag_permutations() {
        for (seconds, expected) in [("12", 12), ("0", 0)] {
            let cli = Cli::try_parse_from(["cutout", "scan", "--seconds", seconds])
                .expect("parser accepts scan duration");
            assert_eq!(cli.command, Command::Scan(ScanArgs { seconds: expected }));
        }

        let default_target = TargetedScanArgs {
            target: target_with(None, None, None),
            scan: ScanArgs {
                seconds: DEFAULT_SCAN_SECONDS,
            },
            profile: SessionProfile::Auto,
            probes: Vec::new(),
            diagnostics_jsonl: false,
            read_only_jsonl: false,
        };
        let connect_cases = [
            (vec!["cutout", "connect"], default_target.clone()),
            (
                vec!["cutout", "connect", "--address", "AA:BB:CC:DD:EE:FF"],
                TargetedScanArgs {
                    target: target_with(Some("AA:BB:CC:DD:EE:FF"), None, None),
                    ..default_target.clone()
                },
            ),
            (
                vec!["cutout", "connect", "--id", "cb-uuid-1234"],
                TargetedScanArgs {
                    target: target_with(None, Some("cb-uuid-1234"), None),
                    ..default_target.clone()
                },
            ),
            (
                vec!["cutout", "connect", "--name-contains", "Aero"],
                TargetedScanArgs {
                    target: target_with(None, None, Some("Aero")),
                    ..default_target.clone()
                },
            ),
            (
                vec![
                    "cutout",
                    "connect",
                    "--seconds",
                    "11",
                    "--name-contains",
                    "Aero",
                ],
                TargetedScanArgs {
                    target: target_with(None, None, Some("Aero")),
                    scan: ScanArgs { seconds: 11 },
                    ..default_target.clone()
                },
            ),
            (
                vec![
                    "cutout",
                    "connect",
                    "--name-contains",
                    "NF2557",
                    "--diagnostics-jsonl",
                ],
                TargetedScanArgs {
                    target: target_with(None, None, Some("NF2557")),
                    diagnostics_jsonl: true,
                    ..default_target.clone()
                },
            ),
            (
                vec![
                    "cutout",
                    "connect",
                    "--name-contains",
                    "NF2557",
                    "--read-only-jsonl",
                ],
                TargetedScanArgs {
                    target: target_with(None, None, Some("NF2557")),
                    read_only_jsonl: true,
                    ..default_target
                },
            ),
        ];

        for (argv, expected) in connect_cases {
            let cli = Cli::try_parse_from(&argv).expect("connect permutation parses");
            assert_eq!(cli.command, Command::Connect(expected), "argv={argv:?}");
        }
    }

    struct CaptureCase<'a> {
        argv: &'a [&'a str],
        address: Option<&'a str>,
        name_contains: Option<&'a str>,
        seconds: u64,
        profile: SessionProfile,
        probes: &'a [ReadProbe],
        reconnect_attempts: usize,
        diagnostics_jsonl: bool,
        pevcap_output: Option<&'a str>,
        pevcap_format: PevcapFormat,
    }

    fn assert_capture_cases(cases: &[CaptureCase<'_>]) {
        for case in cases {
            let cli = Cli::try_parse_from(case.argv).expect("capture variant parses");
            let Command::Capture(args) = cli.command else {
                panic!("expected capture command for {:?}", case.argv);
            };
            assert_eq!(args.target.target.address.as_deref(), case.address);
            assert_eq!(
                args.target.target.name_contains.as_deref(),
                case.name_contains
            );
            assert_eq!(args.target.scan.seconds, case.seconds);
            assert_eq!(args.target.profile, case.profile);
            assert_eq!(args.target.probes, case.probes);
            assert_eq!(
                args.reconnect_attempts,
                MaxReconnectLinks::at_least_one(case.reconnect_attempts)
            );
            assert_eq!(args.target.diagnostics_jsonl, case.diagnostics_jsonl);
            assert_eq!(args.pevcap_output, case.pevcap_output.map(PathBuf::from));
            assert_eq!(args.pevcap_format, case.pevcap_format);
        }
    }

    #[test]
    fn parses_capture_target_variants() {
        assert_capture_cases(&[
            CaptureCase {
                argv: &["cutout", "capture", "--address", "AA:BB:CC:DD:EE:FF"],
                address: Some("AA:BB:CC:DD:EE:FF"),
                name_contains: None,
                seconds: DEFAULT_SCAN_SECONDS,
                profile: SessionProfile::Auto,
                probes: &[],
                reconnect_attempts: 1,
                diagnostics_jsonl: false,
                pevcap_output: None,
                pevcap_format: PevcapFormat::Jsonl,
            },
            CaptureCase {
                argv: &[
                    "cutout",
                    "capture",
                    "--address",
                    "AA:BB:CC:DD:EE:FF",
                    "--name-contains",
                    "NF2557",
                    "--seconds",
                    "21",
                ],
                address: Some("AA:BB:CC:DD:EE:FF"),
                name_contains: Some("NF2557"),
                seconds: 21,
                profile: SessionProfile::Auto,
                probes: &[],
                reconnect_attempts: 1,
                diagnostics_jsonl: false,
                pevcap_output: None,
                pevcap_format: PevcapFormat::Jsonl,
            },
            CaptureCase {
                argv: &[
                    "cutout",
                    "capture",
                    "--name-contains",
                    "NF2557",
                    "--reconnect-attempts",
                    "3",
                ],
                address: None,
                name_contains: Some("NF2557"),
                seconds: DEFAULT_SCAN_SECONDS,
                profile: SessionProfile::Auto,
                probes: &[],
                reconnect_attempts: 3,
                diagnostics_jsonl: false,
                pevcap_output: None,
                pevcap_format: PevcapFormat::Jsonl,
            },
        ]);
    }

    #[test]
    fn parses_capture_profile_and_output_variants() {
        assert_capture_cases(&[
            CaptureCase {
                argv: &[
                    "cutout",
                    "capture",
                    "--name-contains",
                    "Falcon",
                    "--profile",
                    "falcon",
                    "--probe",
                    "identity",
                    "--probe",
                    "firmware",
                ],
                address: None,
                name_contains: Some("Falcon"),
                seconds: DEFAULT_SCAN_SECONDS,
                profile: SessionProfile::Falcon,
                probes: &[ReadProbe::Identity, ReadProbe::Firmware],
                reconnect_attempts: 1,
                diagnostics_jsonl: false,
                pevcap_output: None,
                pevcap_format: PevcapFormat::Jsonl,
            },
            CaptureCase {
                argv: &[
                    "cutout",
                    "capture",
                    "--address",
                    "AA:BB:CC:DD:EE:FF",
                    "--profile",
                    "aero",
                    "--probe",
                    "settings",
                ],
                address: Some("AA:BB:CC:DD:EE:FF"),
                name_contains: None,
                seconds: DEFAULT_SCAN_SECONDS,
                profile: SessionProfile::Aero,
                probes: &[ReadProbe::Settings],
                reconnect_attempts: 1,
                diagnostics_jsonl: false,
                pevcap_output: None,
                pevcap_format: PevcapFormat::Jsonl,
            },
            CaptureCase {
                argv: &[
                    "cutout",
                    "capture",
                    "--name-contains",
                    "NF2557",
                    "--pevcap-output",
                    "session.pevcap",
                    "--pevcap-format",
                    "binary",
                    "--diagnostics-jsonl",
                ],
                address: None,
                name_contains: Some("NF2557"),
                seconds: DEFAULT_SCAN_SECONDS,
                profile: SessionProfile::Auto,
                probes: &[],
                reconnect_attempts: 1,
                diagnostics_jsonl: true,
                pevcap_output: Some("session.pevcap"),
                pevcap_format: PevcapFormat::Binary,
            },
        ]);
    }

    #[test]
    fn parses_capture_and_subscribe_raw_annotations() {
        let cli = Cli::try_parse_from([
            "cutout",
            "capture",
            "--name-contains",
            "NF2557",
            "--capture-label",
            "charging",
            "--capture-privacy",
            "private",
            "--capture-evidence",
            "hardware-tested",
            "--capture-distribution",
            "redistributable",
        ])
        .expect("capture provenance annotations parse");
        let Command::Capture(args) = cli.command else {
            panic!("expected capture command");
        };
        assert_eq!(args.capture_label, Some(CaptureLabelArg::Charging));
        assert_eq!(args.capture_privacy, Some(CapturePrivacyArg::Private));
        assert_eq!(
            args.capture_evidence,
            Some(CaptureEvidenceArg::HardwareTested)
        );
        assert_eq!(
            args.capture_distribution,
            Some(CaptureDistributionArg::Redistributable)
        );

        let raw = Cli::try_parse_from([
            "cutout",
            "subscribe-raw",
            "--name-contains",
            "Unknown PEV",
            "--capture-label",
            "powered-on-stationary",
            "--capture-privacy",
            "private",
            "--capture-evidence",
            "hardware-tested",
            "--pevcap-output",
            "raw.pevcap",
            "--pevcap-format",
            "binary",
        ])
        .expect("subscribe-raw annotations and output parse");
        let Command::SubscribeRaw(raw_args) = raw.command else {
            panic!("expected subscribe-raw command");
        };
        assert_eq!(
            raw_args.capture_label,
            Some(CaptureLabelArg::PoweredOnStationary)
        );
        assert_eq!(raw_args.capture_privacy, Some(CapturePrivacyArg::Private));
        assert_eq!(
            raw_args.capture_evidence,
            Some(CaptureEvidenceArg::HardwareTested)
        );
        assert_eq!(raw_args.capture_distribution, None);
        assert_eq!(raw_args.pevcap_output, Some(PathBuf::from("raw.pevcap")));
        assert_eq!(raw_args.pevcap_format, PevcapFormat::Binary);
    }

    #[test]
    fn parses_dashboard_variants() {
        let dashboard_cases = [
            (
                vec!["cutout", "dashboard", "--demo", "--device", "Aero NF2557"],
                DashboardArgs {
                    demo: true,
                    pevcap: None,
                    pevcap_format: PevcapFormat::Jsonl,
                    device: Some("Aero NF2557".to_owned()),
                    profile: SessionProfile::Auto,
                    scan: ScanArgs {
                        seconds: DEFAULT_SCAN_SECONDS,
                    },
                },
            ),
            (
                vec![
                    "cutout",
                    "dashboard",
                    "--device",
                    "NF2557",
                    "--seconds",
                    "12",
                ],
                DashboardArgs {
                    demo: false,
                    pevcap: None,
                    pevcap_format: PevcapFormat::Jsonl,
                    device: Some("NF2557".to_owned()),
                    profile: SessionProfile::Auto,
                    scan: ScanArgs { seconds: 12 },
                },
            ),
            (
                vec![
                    "cutout",
                    "dashboard",
                    "--pevcap",
                    "aero.pevcap",
                    "--pevcap-format",
                    "binary",
                ],
                DashboardArgs {
                    demo: false,
                    pevcap: Some(PathBuf::from("aero.pevcap")),
                    pevcap_format: PevcapFormat::Binary,
                    device: None,
                    profile: SessionProfile::Auto,
                    scan: ScanArgs {
                        seconds: DEFAULT_SCAN_SECONDS,
                    },
                },
            ),
        ];
        for (argv, expected) in dashboard_cases {
            let cli = Cli::try_parse_from(&argv).expect("dashboard variant parses");
            assert_eq!(cli.command, Command::Dashboard(expected), "argv={argv:?}");
        }
    }

    #[test]
    fn parses_pevcap_replay_variants() {
        let replay_cases = [
            (
                vec![
                    "cutout",
                    "pevcap",
                    "replay",
                    "--input",
                    "session.pevcap",
                    "--input-format",
                    "binary",
                ],
                (
                    PevcapFormat::Binary,
                    PevcapReplayProfile::Auto,
                    false,
                    false,
                ),
            ),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "replay",
                    "--input",
                    "vesc.jsonl",
                    "--input-format",
                    "jsonl",
                    "--profile",
                    "vesc",
                ],
                (PevcapFormat::Jsonl, PevcapReplayProfile::Vesc, false, false),
            ),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "replay",
                    "--input",
                    "session.pevcap",
                    "--input-format",
                    "jsonl",
                    "--diagnostics-jsonl",
                ],
                (PevcapFormat::Jsonl, PevcapReplayProfile::Auto, true, false),
            ),
            (
                vec![
                    "cutout",
                    "pevcap",
                    "replay",
                    "--input",
                    "session.pevcap",
                    "--input-format",
                    "jsonl",
                    "--read-only-jsonl",
                ],
                (PevcapFormat::Jsonl, PevcapReplayProfile::Auto, false, true),
            ),
        ];
        for (argv, (input_format, profile, diagnostics_jsonl, read_only_jsonl)) in replay_cases {
            let cli = Cli::try_parse_from(&argv).expect("replay variant parses");
            let Command::Pevcap(PevcapArgs {
                command: PevcapCommand::Replay(args),
            }) = cli.command
            else {
                panic!("expected pevcap replay for {argv:?}");
            };
            assert_eq!(args.input_format, input_format);
            assert_eq!(args.profile, profile);
            assert_eq!(args.diagnostics_jsonl, diagnostics_jsonl);
            assert_eq!(args.read_only_jsonl, read_only_jsonl);
            assert_eq!(args.vesc_drivetrain, None);
        }
    }

    #[test]
    fn parses_pevcap_replay_checked_fractional_geometry() {
        let base = [
            "cutout",
            "pevcap",
            "replay",
            "--input",
            "ride.pevcap",
            "--input-format",
            "binary",
            "--profile",
            "vesc",
            "--vesc-drivetrain",
        ];
        let cli = Cli::try_parse_from(base.into_iter().chain(["90/7/2.5"])).unwrap();
        let Command::Pevcap(PevcapArgs {
            command: PevcapCommand::Replay(args),
        }) = cli.command
        else {
            panic!("replay expected")
        };
        assert_eq!(
            args.vesc_drivetrain,
            Some(cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap())
        );
        for value in [
            "0/7/2.5",
            "90/0/2.5",
            "90/7/0",
            "90/7",
            "90/7/2.5/3",
            "90/7/2.5001",
        ] {
            assert!(
                Cli::try_parse_from(base.into_iter().chain([value])).is_err(),
                "accepted {value}"
            );
        }
    }

    #[test]
    fn parses_max_reconnect_links_clamps_to_at_least_one() {
        assert_eq!(
            super::parse_max_reconnect_links("0"),
            Ok(MaxReconnectLinks::at_least_one(1))
        );
        assert_eq!(
            super::parse_max_reconnect_links("3"),
            Ok(MaxReconnectLinks::at_least_one(3))
        );
        assert!(super::parse_max_reconnect_links("nope").is_err());
    }

    #[test]
    fn target_and_scan_conversions_preserve_fields() {
        let target: cutout_btle::ConnectionTarget = TargetArgs {
            address: Some("AA:BB:CC:DD:EE:FF".to_owned()),
            identifier: None,
            name_contains: Some("Aero".to_owned()),
        }
        .into();
        assert_eq!(target.address.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(target.identifier, None);
        assert_eq!(target.name_contains.as_deref(), Some("Aero"));

        let id_target: cutout_btle::ConnectionTarget = TargetArgs {
            address: None,
            identifier: Some("cb-uuid-1234".to_owned()),
            name_contains: None,
        }
        .into();
        assert_eq!(id_target.identifier.as_deref(), Some("cb-uuid-1234"));

        let empty: cutout_btle::ConnectionTarget = TargetArgs {
            address: None,
            identifier: None,
            name_contains: None,
        }
        .into();
        assert_eq!(empty, cutout_btle::ConnectionTarget::default());

        let args = TargetedScanArgs {
            target: TargetArgs {
                address: None,
                identifier: None,
                name_contains: Some("NF2557".to_owned()),
            },
            scan: ScanArgs { seconds: 30 },
            profile: SessionProfile::Auto,
            probes: Vec::new(),
            diagnostics_jsonl: false,
            read_only_jsonl: false,
        };
        assert_eq!(args.seconds(), 30);
        assert_eq!(args.profile(), SessionProfile::Auto);
        assert_eq!(args.probes(), &[]);
        assert_eq!(args.into_target().name_contains.as_deref(), Some("NF2557"));
    }

    #[test]
    fn parses_protocol_native_aero_setting_aliases() {
        for (alias, expected) in [
            ("tlt", AeroSetting::TiltbackSpeed),
            ("pwt", AeroSetting::Pwm),
            ("alm", AeroSetting::AlarmSpeed),
            ("ang", AeroSetting::Angle),
            ("md", AeroSetting::PedalHardness),
        ] {
            assert_eq!(AeroSetting::from_str(alias, true), Ok(expected));
        }
    }

    #[test]
    fn rejects_invalid_commands_arguments_and_conflicts() {
        let cases = [
            (
                vec!["cutout"],
                ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand,
            ),
            (vec!["cutout", "pair"], ErrorKind::InvalidSubcommand),
            (
                vec!["cutout", "capture-aero", "--name-contains", "NF2557"],
                ErrorKind::InvalidSubcommand,
            ),
            (
                vec!["cutout", "scan", "--seconds", "-1"],
                ErrorKind::UnknownArgument,
            ),
            (
                vec!["cutout", "scan", "--seconds", "soon"],
                ErrorKind::ValueValidation,
            ),
            (vec!["cutout", "scan", "--seconds"], ErrorKind::InvalidValue),
            (
                vec!["cutout", "scan", "--address", "AA:BB:CC:DD:EE:FF"],
                ErrorKind::UnknownArgument,
            ),
            (
                vec!["cutout", "connect", "--device", "Aero"],
                ErrorKind::UnknownArgument,
            ),
            (
                vec!["cutout", "capture", "--write"],
                ErrorKind::UnknownArgument,
            ),
            (
                vec!["cutout", "dashboard", "--demo", "--pevcap", "aero.pevcap"],
                ErrorKind::ArgumentConflict,
            ),
        ];

        for (argv, expected_kind) in cases {
            let Err(error) = Cli::try_parse_from(&argv) else {
                panic!("expected error for {argv:?}");
            };
            assert_eq!(error.kind(), expected_kind, "argv={argv:?}");
        }
    }

    #[test]
    fn top_level_help_covers_safety_scope_and_examples() {
        let top_short = Cli::command().render_help().to_string();
        assert_contains_all(
            &top_short,
            &[
                "Inspect and capture read-only BTLE data",
                "Usage: cutout <COMMAND>",
                "scan",
                "connect",
                "capture",
                "pevcap",
                "validation",
                "vesc-probe",
                "dashboard",
            ],
        );

        let top_long = Cli::command().render_long_help().to_string();
        assert_contains_all(
            &top_long,
            &[
                "read-only",
                "only mutating",
                "stationary safety confirmation",
                "Target selection:",
                "When neither target filter is supplied",
                "first matching peripheral",
                "Examples:",
                "cutout scan --seconds 10",
                "cutout connect --id <platform-id> --profile aero",
                "cutout connect --address AA:BB:CC:DD:EE:FF --seconds 8",
                "cutout subscribe-raw --name-contains NF2557",
                "cutout capture --id <platform-id> --seconds 20 --profile aero",
                "cutout pevcap convert --input session.pevcap.jsonl",
                "cutout validation",
                "cutout vesc-probe --name-contains \"VESC BLE UART\"",
                "cutout aero-write --id <platform-id>",
                "cutout dashboard",
            ],
        );
    }

    #[test]
    fn subcommand_help_covers_safety_scope_and_flags() {
        let subcommand_checks: [(&str, &[&str], &[&str]); 5] = [
            (
                "scan",
                &[
                    "List nearby BLE peripherals",
                    "Usage: scan [OPTIONS]",
                    "--seconds <SECONDS>",
                ],
                &[
                    "one observation per",
                    "platform identifier or address",
                    "advertised service UUIDs",
                    "manufacturer-data summaries",
                    "candidate family hints",
                    "hints only",
                    "RSSI",
                    "default: 5",
                ],
            ),
            (
                "connect",
                &[
                    "Inspect GATT services",
                    "Usage: connect [OPTIONS]",
                    "--address <ADDR>",
                    "--name-contains <TEXT>",
                    "--seconds <SECONDS>",
                ],
                &[
                    "discover its GATT services",
                    "service/characteristic tree",
                    "Live connect requires an explicit protocol profile",
                    "advertised names never select a protocol",
                    "settings to request the protocol settings readback",
                    "Bluetooth address to select from scan results",
                    "Case-sensitive substring",
                ],
            ),
            (
                "capture",
                &[
                    "Capture read-only protocol evidence",
                    "Usage: capture [OPTIONS]",
                    "--address <ADDR>",
                    "--name-contains <TEXT>",
                    "--seconds <SECONDS>",
                ],
                &[
                    "Live capture requires an explicit protocol profile",
                    "--profile falcon",
                    "advertised names never select a protocol",
                    "raw notification payloads",
                    "Review it before sharing logs publicly",
                    "selected read-only protocol profile",
                    "device identifiers",
                ],
            ),
            (
                "dashboard",
                &[
                    "Open the interactive read-only dashboard",
                    "Usage: dashboard",
                ],
                &[
                    "Ratatui dashboard",
                    "Termina terminal backend",
                    "selects the protocol session after connection",
                    "never used as protocol identity",
                    "does not modify the device",
                ],
            ),
            (
                "validation",
                &[
                    "Print the generated hardware validation matrix",
                    "Usage: validation",
                ],
                &[
                    "generated hardware validation matrix",
                    "capture IDs",
                    "tested fields",
                    "unverified fields",
                ],
            ),
        ];
        for (name, short_needles, long_needles) in subcommand_checks {
            assert_contains_all(&short_help_for(name), short_needles);
            assert_contains_all(&long_help_for(name), long_needles);
        }
        assert_contains_all(
            &long_help_for("pevcap"),
            &[
                "capture files",
                "without connecting to Bluetooth hardware",
                "JSONL",
                "binary",
            ],
        );
    }
}
