#![cfg_attr(test, allow(clippy::disallowed_macros))]
#![forbid(unsafe_code)]
#![deny(rustdoc::broken_intra_doc_links)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::expect_used, clippy::panic, clippy::unwrap_used)
)]

//! Core types and setup scaffolding for Cutout.

#[cfg(feature = "http")]
pub mod http;

use std::{
    cmp::Ordering,
    fmt,
    marker::PhantomData,
    ops::{Deref, RangeInclusive},
};

use arrayvec::ArrayVec;
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

mod pevcap;
pub use pevcap::*;
#[cfg(feature = "serde")]
mod pevcap_vesc_context;
#[cfg(feature = "serde")]
pub use pevcap_vesc_context::*;
mod capture_research;
pub use capture_research::*;
mod capture_annotations;
pub use capture_annotations::*;
#[cfg(feature = "serde")]
mod capture_submission;
#[cfg(feature = "serde")]
pub use capture_submission::*;
#[cfg(feature = "serde")]
mod capture_evidence;
#[cfg(feature = "serde")]
pub use capture_evidence::*;
mod capture_batch;
pub use capture_batch::*;
mod battery_current;
pub use battery_current::*;
mod battery_esr;
pub use battery_esr::*;
mod battery_ocv;
pub use battery_ocv::*;
mod battery_soc;
pub use battery_soc::*;
mod battery_sag_math;
pub use battery_sag_math::*;
mod battery_estimator;
pub use battery_estimator::*;
mod battery_pack;
pub use battery_pack::*;
mod controller_battery;
pub use controller_battery::*;
mod battery_page;
pub use battery_page::*;
mod ffi;
pub use ffi::*;
mod session_state;
pub use session_state::*;
mod vesc_drivetrain;
pub use vesc_drivetrain::*;
mod vehicle;
pub use vehicle::*;
mod connection_lifecycle;
pub use connection_lifecycle::*;
mod capture_lifecycle;
pub use capture_lifecycle::*;
mod ride_lifecycle;
pub use ride_lifecycle::*;
mod rider_dashboard;
pub use rider_dashboard::*;
mod ride_analytics;
pub use ride_analytics::*;
pub mod ride_energy;
pub mod ride_measurements;
pub use ride_measurements::{
    RideMeasurementSample, RideMeasurementsReport, analyze_ride_measurements,
};
pub mod ride_peaks;
mod ride_video;
pub use ride_video::*;
mod ride_cockpit;
pub use ride_cockpit::*;
mod horizon;
pub use horizon::*;
mod ride_display;
pub use ride_display::*;
mod demo_simulator;
pub use demo_simulator::*;
mod camera;
pub use camera::*;
mod energy_estimate;
pub use energy_estimate::*;
mod melk_controls;
pub use melk_controls::*;
mod rgb_lighting;
pub use rgb_lighting::*;
mod turn_signals;
pub use turn_signals::*;
mod settings;
pub use settings::*;
mod device_settings;
pub use device_settings::*;
mod device_actions;
pub use device_actions::*;
mod phone_alarm;
pub use phone_alarm::*;
mod phone_drive;
pub use phone_drive::*;

#[cfg(test)]
mod gatt_channel_tests;

mod timestamps_link;
pub use timestamps_link::*;

mod commands;
pub use commands::*;

mod protocol_catalog;
pub use protocol_catalog::*;

mod parser;
pub use parser::*;

mod quantities;
pub use quantities::*;

mod telemetry;
pub use telemetry::*;

mod session_transport;
pub use session_transport::*;
/// Returns the crate name used by setup smoke tests.
#[must_use]
pub const fn crate_name() -> &'static str {
    "cutout-core"
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
