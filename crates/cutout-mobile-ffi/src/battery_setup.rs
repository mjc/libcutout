//! Device-local capacity configuration. No transport writes.
use crate::{CutoutSessionStateHandle, MobileConnectionAttemptTokenDto};
use cutout_application::session::{BatterySetup, BatterySetupError, BatterySetupInput};
use cutout_core::ConnectionAttemptToken;
use libcutout_persistence as persistence;

#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileBatteryCapacitySourceDto {
    Unknown,
    Stock,
    Controller,
    Rider,
    Variant,
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryVariantDto {
    pub id: String,
    pub label: String,
    pub watt_hours: u32,
    pub series_cells: Option<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatterySetupDto {
    /// Revision used by setup edits as their expected configuration revision.
    pub revision: u64,
    pub source: MobileBatteryCapacitySourceDto,
    pub capacity_wh: Option<u32>,
    pub saved_wh: Option<u32>,
    pub automatic_wh: Option<u32>,
    pub series_cells: Option<u16>,
    pub candidates: Vec<MobileBatteryVariantDto>,
    pub needs_review: bool,
    pub can_edit: bool,
    /// Compatibility alias of `revision`; existing Swift and Kotlin callers still read this field.
    pub pack_revision: u64,
    pub selected_variant_id: Option<String>,
    pub confirmed_series_cells: Option<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct MobileBatteryDraftDto {
    pub expected_revision: u64,
    pub watt_hours: String,
    pub amp_hours: String,
    pub nominal_volts: String,
    pub variant_id: Option<String>,
    pub confirm_conflict: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error, uniffi::Error)]
pub enum MobileBatterySetupError {
    #[error("Check the battery rating")]
    InvalidInput,
    #[error("Check the installed battery")]
    Conflict,
    #[error("Vehicle or saved battery changed")]
    Stale,
    #[error("Stop before changing capacity")]
    Moving,
    #[error("Battery storage unavailable")]
    Storage,
}

impl From<BatterySetupError> for MobileBatterySetupError {
    fn from(value: BatterySetupError) -> Self {
        match value {
            BatterySetupError::InvalidInput => Self::InvalidInput,
            BatterySetupError::Conflict => Self::Conflict,
            BatterySetupError::Moving => Self::Moving,
            BatterySetupError::Stale => Self::Stale,
        }
    }
}

impl From<persistence::StorageError> for MobileBatterySetupError {
    fn from(value: persistence::StorageError) -> Self {
        match value {
            persistence::StorageError::BatteryPackRevisionConflict { .. } => Self::Stale,
            persistence::StorageError::BatteryPackInvalidInput => Self::InvalidInput,
            _ => Self::Storage,
        }
    }
}

impl From<BatterySetup> for MobileBatterySetupDto {
    fn from(state: BatterySetup) -> Self {
        use MobileBatteryCapacitySourceDto as Source;
        let (source, selected_variant_id) = match state
            .saved
            .as_ref()
            .map(cutout_core::BatteryPackDraft::selection)
        {
            Some(cutout_core::BatteryPackSelection::StockVariant { variant_key, .. }) => {
                (Source::Variant, Some(variant_key.clone()))
            }
            Some(_) => (Source::Rider, None),
            None if state.automatic.is_none() => (Source::Unknown, None),
            None if state.controller => (Source::Controller, None),
            None => (Source::Stock, None),
        };
        Self {
            revision: state.revision,
            source,
            capacity_wh: state.effective.map(cutout_core::Energy::as_watt_hours),
            saved_wh: state
                .saved
                .as_ref()
                .and_then(|draft| draft.energy().ok())
                .map(cutout_core::Energy::as_watt_hours),
            automatic_wh: state.automatic.map(cutout_core::Energy::as_watt_hours),
            series_cells: state.reported_series.map(|s| u16::from(s.get())),
            candidates: state
                .candidates
                .into_iter()
                .map(|v| MobileBatteryVariantDto {
                    id: v.id,
                    label: v.label,
                    watt_hours: v.watt_hours,
                    series_cells: v.series_cells,
                })
                .collect(),
            needs_review: state.needs_review,
            can_edit: state.can_edit,
            pack_revision: state.revision,
            selected_variant_id,
            confirmed_series_cells: state
                .saved
                .as_ref()
                .and_then(cutout_core::BatteryPackDraft::confirmed_series_cells)
                .map(|s| u16::from(s.get())),
        }
    }
}

/// One read of live pack evidence and storage readiness under the session lock.
#[derive(Debug, uniffi::Record)]
pub struct MobileBatterySetupPlanDto {
    pub setup: Option<MobileBatterySetupDto>,
    pub restored: bool,
    pub restore_id: Option<u64>,
}

#[uniffi::export]
impl CutoutSessionStateHandle {
    /// Session events may schedule storage. Readbacks and completions only render.
    #[must_use]
    pub fn plan_battery_setup(
        &self,
        token: MobileConnectionAttemptTokenDto,
        request_restore: bool,
    ) -> MobileBatterySetupPlanDto {
        let token = token.into();
        let mut session = self.lock_inner();
        MobileBatterySetupPlanDto {
            setup: session.battery_setup(&token).map(Into::into),
            restored: session.battery_setup_restored(&token),
            restore_id: request_restore
                .then(|| session.begin_battery_restore(&token))
                .flatten(),
        }
    }

    /// Permit a new request after an unsuccessful storage effect.
    pub fn finish_battery_restore(&self, token: MobileConnectionAttemptTokenDto, id: u64) {
        self.lock_inner().finish_battery_restore(&token.into(), id);
    }

    /// Refresh a verified attempt from local storage off the UI thread.
    /// # Errors
    /// Reports a stale connection, unavailable storage or rejected configuration.
    pub fn restore_connection_battery_setup(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Result<MobileBatterySetupDto, MobileBatterySetupError> {
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let token: ConnectionAttemptToken = token.into();
        let id = token.platform_identifier();
        if !self
            .lock_inner()
            .session_state()
            .connection
            .is_verified(&token)
        {
            return Err(MobileBatterySetupError::Stale);
        }
        let loaded = if let Some(db) = &self.diagnostic_database {
            db.get_garage_battery_pack(id)?
        } else {
            self.demo_in_memory.as_ref().and_then(|demo| {
                demo.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .battery_packs
                    .get(id)
                    .cloned()
            })
        };
        let saved = loaded.unwrap_or_else(|| persistence::GarageBatteryPackSnapshot {
            platform_identifier: id.to_owned(),
            revision: 0,
            draft: None,
        });
        let applied = self
            .lock_inner()
            .apply_battery_setup(&token, saved)
            .map(Into::into)
            .ok_or(MobileBatterySetupError::Stale)?;
        self.signal_battery_estimator_projection_changed();
        Ok(applied)
    }

    /// In-memory projection only, including new controller and BMS evidence.
    #[must_use]
    pub fn connection_battery_setup(
        &self,
        token: MobileConnectionAttemptTokenDto,
    ) -> Option<MobileBatterySetupDto> {
        self.lock_inner()
            .battery_setup(&token.into())
            .map(Into::into)
    }

    /// # Errors
    /// Reports a stale connection, unavailable storage or rejected configuration.
    pub fn save_connection_battery_setup(
        &self,
        token: MobileConnectionAttemptTokenDto,
        draft: MobileBatteryDraftDto,
    ) -> Result<MobileBatterySetupDto, MobileBatterySetupError> {
        self.update_battery_setup(
            &token.into(),
            draft.expected_revision,
            Some(BatterySetupInput {
                watt_hours: draft.watt_hours,
                amp_hours: draft.amp_hours,
                nominal_volts: draft.nominal_volts,
                variant_id: draft.variant_id,
                confirm_conflict: draft.confirm_conflict,
            }),
        )
    }

    /// # Errors
    /// Reports a stale connection, unavailable storage or rejected configuration.
    pub fn reset_connection_battery_setup(
        &self,
        token: MobileConnectionAttemptTokenDto,
        expected_revision: u64,
    ) -> Result<MobileBatterySetupDto, MobileBatterySetupError> {
        self.update_battery_setup(&token.into(), expected_revision, None)
    }
}

impl CutoutSessionStateHandle {
    fn update_battery_setup(
        &self,
        token: &ConnectionAttemptToken,
        revision: u64,
        input: Option<BatterySetupInput>,
    ) -> Result<MobileBatterySetupDto, MobileBatterySetupError> {
        let _selection = self
            .configuration_updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let current = self
            .lock_inner()
            .battery_setup(token)
            .ok_or(MobileBatterySetupError::Stale)?;
        current.check_edit(revision)?;
        let draft = input.map(|value| current.prepare(value)).transpose()?;
        let id = token.platform_identifier();
        // Storage is serialized with configuration changes, never with incoming telemetry.
        let saved = if let Some(db) = &self.diagnostic_database {
            db.compare_and_set_garage_battery_pack(id, revision, draft)?
        } else if let Some(demo) = &self.demo_in_memory {
            let mut demo = demo
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if demo.battery_packs.get(id).map_or(0, |pack| pack.revision) != revision {
                return Err(MobileBatterySetupError::Stale);
            }
            let saved = persistence::GarageBatteryPackSnapshot {
                platform_identifier: id.to_owned(),
                revision: revision
                    .checked_add(1)
                    .ok_or(MobileBatterySetupError::Stale)?,
                draft,
            };
            demo.battery_packs.insert(id.to_owned(), saved.clone());
            saved
        } else {
            return Err(MobileBatterySetupError::Storage);
        };
        let applied = self
            .lock_inner()
            .apply_battery_setup(token, saved)
            .map(Into::into)
            .ok_or(MobileBatterySetupError::Stale)?;
        self.signal_battery_estimator_projection_changed();
        Ok(applied)
    }
}
