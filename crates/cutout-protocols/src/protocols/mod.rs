//! Per-protocol family modules for Personal Electric Vehicles (PEVs), standalone Smart BMS units,
//! and BLE telemetry bridges.
//!
//! Each protocol family lives in its own isolated submodule under `protocols/<family>/`
//! (or `protocols/bms/<family>/` and `protocols/bridges/<family>/`) following a consistent layout:
//!
//! - `frame.rs` — bounded, allocation-free wire framing, escaping, and integrity verification
//!   reusing [`crate::wire_crc`].
//! - `telemetry.rs` — pure semantic decoding of accepted frames into typed `cutout_core` quantities
//!   with explicit `VerificationStatus`, `ValueQuality`, and raw-field preservation.
//! - `session.rs` — read-only [`ReadOnlyProtocolCodec`] adapter wrapped in [`GenericReadOnlySession`]
//!   emitting typed `SessionOutput`s.

pub mod ble_cycling;
pub mod bms;
pub mod bosch_ldi;
pub mod bridges;
pub mod catalog;
pub mod cowboy;
pub mod fardriver;
pub mod fiido;
pub mod inmotion_v1;
pub mod inmotion_v2;
pub mod kingsong;
pub mod lenzod;
pub mod mahle;
pub mod ninebot_es;
pub mod ninebot_one;
pub mod ninebot_z;
pub mod onewheel_fm;
pub mod shimano_steps;
pub mod stark_varg;
pub mod tenways;
pub mod tuya_ble;
pub mod vesc_float;
pub mod xbot;
pub mod xiaomi_m365;
pub mod zero_gen3;
pub mod zydtech;

pub use catalog::{PROTOCOL_DESCRIPTORS, find_protocol_descriptor};

use core::fmt;
use cutout_core::{
    Capabilities, CommandKind, ControlRefusal, ControlRefusalReason, DeviceEvent, GattChannel,
    Measured, MonotonicTimestamp, ProtocolSession, SessionInput, SessionOutput, TransportAction,
    ValueQuality, ValueSource, VehicleKind, VerificationStatus,
};

/// Logical endpoint role of a protocol stream, kept separate from physical [`VehicleKind`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ProtocolEndpointRole {
    /// Whole-vehicle BLE endpoint (for example an EUC, scooter, or ebike main board).
    WholeVehicle,
    /// Generic motor controller that can live in multiple vehicle classes.
    Controller,
    /// Standalone Battery Management System peripheral.
    StandaloneBms,
    /// Standard BLE cycling sensor (CSC, CPS, FTMS, Battery Service).
    CyclingSensor,
    /// External BLE-to-UART / CAN logger or telemetry bridge.
    Bridge,
}

/// Uniform read-only protocol codec contract implemented by every protocol family.
///
/// Wrapping any codec in [`GenericReadOnlySession`] produces a synchronous,
/// transport-independent [`ProtocolSession`] without adding match arms across
/// core, FFI, or native clients.
pub trait ReadOnlyProtocolCodec: fmt::Debug + Send {
    /// Stable lowercase machine identifier for this protocol (for example `"jbd-bms"`).
    fn protocol_id(&self) -> &'static str;

    /// Human-readable protocol name.
    fn display_name(&self) -> &'static str;

    /// Logical endpoint role (kept independent of `VehicleKind`).
    fn endpoint_role(&self) -> ProtocolEndpointRole;

    /// Physical vehicle class implied by validated protocol semantics, if any.
    ///
    /// Generic controllers, standalone BMS units, standard sensors, and bridges return `None`.
    fn inherent_vehicle_kind(&self) -> Option<VehicleKind> {
        None
    }

    /// Read-only commands supported by this codec.
    fn capabilities(&self) -> Capabilities;

    /// GATT characteristics to subscribe to when the transport link comes up.
    fn subscribe_channels(&self) -> &'static [GattChannel];

    /// Clears partial reassembly buffers and transient link state on disconnect.
    fn reset(&mut self);

    /// Ingests one BLE notification chunk and appends any resulting typed outputs.
    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    );

    /// Schedules bounded, read-only poll writes for a supported read command.
    fn encode_read_command(
        &mut self,
        _kind: CommandKind,
        _at: MonotonicTimestamp,
        _output: &mut Vec<SessionOutput>,
    ) {
    }
}

/// Generic, read-only [`ProtocolSession`] reactor for any [`ReadOnlyProtocolCodec`].
///
/// Subscribes on link-up, resets partial buffers on link-down, forwards notifications
/// to the codec, and explicitly refuses every write/control/actuation command.
#[derive(Clone, Debug)]
pub struct GenericReadOnlySession<C> {
    codec: C,
}

impl<C: Default> Default for GenericReadOnlySession<C> {
    fn default() -> Self {
        Self::new(C::default())
    }
}

impl<C> GenericReadOnlySession<C> {
    /// Wraps a protocol codec in a generic read-only session.
    #[must_use]
    pub const fn new(codec: C) -> Self {
        Self { codec }
    }

    /// Returns a shared reference to the underlying protocol codec.
    #[must_use]
    pub const fn codec(&self) -> &C {
        &self.codec
    }

    /// Returns a mutable reference to the underlying protocol codec.
    pub const fn codec_mut(&mut self) -> &mut C {
        &mut self.codec
    }
}

impl<C: ReadOnlyProtocolCodec> ProtocolSession for GenericReadOnlySession<C> {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::LinkUp(_) => {
                self.codec.reset();
                for &channel in self.codec.subscribe_channels() {
                    output.push(SessionOutput::Transport(TransportAction::Subscribe {
                        channel,
                    }));
                }
            }
            SessionInput::LinkDown => {
                self.codec.reset();
            }
            SessionInput::Notification {
                channel,
                service,
                bytes,
                monotonic_ms,
            } => {
                self.codec
                    .ingest_notification(channel, service, bytes, monotonic_ms, output);
            }
            SessionInput::Command(command) => {
                let kind = command.kind();
                if self.codec.capabilities().supports_command_kind(kind) {
                    self.codec
                        .encode_read_command(kind, MonotonicTimestamp::new(0), output);
                } else {
                    output.push(SessionOutput::Event(DeviceEvent::ControlRefusal(
                        ControlRefusal {
                            command: kind,
                            safety_class: command.safety_class(),
                            reason: ControlRefusalReason::UnsupportedCommand,
                        },
                    )));
                }
            }
            SessionInput::Tick { .. } => {}
        }
    }
}

/// Static catalog descriptor for a registered PEV protocol family.
#[derive(Clone, Copy, Debug)]
pub struct ProtocolDescriptor {
    /// Stable lowercase identifier (for example `"jbd-bms"`).
    pub id: &'static str,
    /// Human-readable display name.
    pub display_name: &'static str,
    /// Logical endpoint role.
    pub endpoint_role: ProtocolEndpointRole,
    /// Physical vehicle class implied by validated protocol semantics, if any.
    pub inherent_vehicle_kind: Option<VehicleKind>,
    /// Full 128-bit GATT service UUIDs associated with this protocol.
    pub service_channels: &'static [GattChannel],
    /// Full 128-bit GATT notify/read characteristic UUIDs.
    pub notify_channels: &'static [GattChannel],
    /// Full 128-bit GATT write characteristic UUIDs (empty for passive-only protocols).
    pub write_channels: &'static [GattChannel],
    /// Current verification status (`SourceVerified` until hardware capture proves otherwise).
    pub verification: VerificationStatus,
    /// Constructor returning a transport-independent read-only [`ProtocolSession`].
    pub construct_session: fn() -> Box<dyn ProtocolSession + Send>,
}

/// Shared checked wire-byte readers for protocol parsers (zero indexing, zero panics).
#[allow(dead_code)]
pub(crate) mod wire {
    /// Reads a big-endian `u16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn be_u16(bytes: &[u8], start: usize) -> Option<u16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(u16::from_be_bytes(raw))
    }

    /// Reads a big-endian `i16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn be_i16(bytes: &[u8], start: usize) -> Option<i16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(i16::from_be_bytes(raw))
    }

    /// Reads a little-endian `u16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn le_u16(bytes: &[u8], start: usize) -> Option<u16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(u16::from_le_bytes(raw))
    }

    /// Reads a little-endian `i16` at `start..start + 2`.
    #[must_use]
    pub(crate) fn le_i16(bytes: &[u8], start: usize) -> Option<i16> {
        let end = start.checked_add(2)?;
        let raw: [u8; 2] = bytes.get(start..end)?.try_into().ok()?;
        Some(i16::from_le_bytes(raw))
    }

    /// Reads an unsigned 24-bit big-endian integer at `start..start + 3`.
    #[must_use]
    pub(crate) fn be_u24(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(3)?;
        let raw: [u8; 3] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes([0, raw[0], raw[1], raw[2]]))
    }

    /// Reads a big-endian `u32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn be_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_be_bytes(raw))
    }

    /// Reads a little-endian `u32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn le_u32(bytes: &[u8], start: usize) -> Option<u32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(u32::from_le_bytes(raw))
    }

    /// Reads a little-endian `i32` at `start..start + 4`.
    #[must_use]
    pub(crate) fn le_i32(bytes: &[u8], start: usize) -> Option<i32> {
        let end = start.checked_add(4)?;
        let raw: [u8; 4] = bytes.get(start..end)?.try_into().ok()?;
        Some(i32::from_le_bytes(raw))
    }

    /// Trims trailing NUL bytes and ASCII whitespace from a fixed-width wire string field.
    #[must_use]
    pub(crate) fn ascii_trimmed(bytes: &[u8]) -> Option<&str> {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let slice = bytes.get(..end)?;
        let text = core::str::from_utf8(slice).ok()?.trim();
        (!text.is_empty()).then_some(text)
    }
}

/// Wraps a source-verified measured value with standard `Measured` provenance.
#[must_use]
pub(crate) const fn source_verified<T>(value: T) -> Measured<T> {
    Measured {
        value,
        source: ValueSource::Reported,
        quality: ValueQuality::Known,
        verification: VerificationStatus::SourceVerified,
    }
}
