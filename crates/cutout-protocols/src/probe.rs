use cutout_core::{CommandKind, ProtocolFamily};

use crate::RequestFixtureError;

/// NOSFET/Veteran-family read-only probe identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AeroProbe {
    /// Request identity/model information.
    Identity,

    /// Request firmware or protocol version information.
    FirmwareInfo,

    /// Request live telemetry.
    Telemetry,

    /// Request battery or BMS information.
    BatteryInfo,

    /// Request historical fault information.
    FaultHistory,

    /// Request current settings information.
    Settings,
}

impl AeroProbe {
    /// Maps a generic command kind to an Aero/Veteran probe.
    #[must_use]
    pub const fn from_command_kind(kind: CommandKind) -> Option<Self> {
        match kind {
            CommandKind::RequestIdentity => Some(Self::Identity),
            CommandKind::RequestFirmwareInfo => Some(Self::FirmwareInfo),
            CommandKind::RequestTelemetry => Some(Self::Telemetry),
            CommandKind::RequestBatteryInfo => Some(Self::BatteryInfo),
            CommandKind::RequestFaultHistory => Some(Self::FaultHistory),
            CommandKind::RequestSettings => Some(Self::Settings),
            CommandKind::RequestDiagnostics
            | CommandKind::ResetTripMeter
            | CommandKind::GyroCalibration
            | CommandKind::SetSetting
            | CommandKind::SetLights
            | CommandKind::SetTaillight
            | CommandKind::SoundHorn
            | CommandKind::SetRawMotorCurrent => None,
        }
    }

    /// Returns the generic command kind correlated with this probe.
    #[must_use]
    pub const fn command_kind(self) -> CommandKind {
        match self {
            Self::Identity => CommandKind::RequestIdentity,
            Self::FirmwareInfo => CommandKind::RequestFirmwareInfo,
            Self::Telemetry => CommandKind::RequestTelemetry,
            Self::BatteryInfo => CommandKind::RequestBatteryInfo,
            Self::FaultHistory => CommandKind::RequestFaultHistory,
            Self::Settings => CommandKind::RequestSettings,
        }
    }
}

/// Begode-family read-only probe identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FalconProbe {
    /// Request identity/model information.
    Identity,

    /// Request firmware or protocol version information.
    FirmwareInfo,

    /// Request live telemetry.
    Telemetry,

    /// Request battery or BMS information.
    BatteryInfo,
}

impl FalconProbe {
    /// Maps a generic command kind to a Begode/Falcon probe.
    #[must_use]
    pub const fn from_command_kind(kind: CommandKind) -> Option<Self> {
        match kind {
            CommandKind::RequestIdentity => Some(Self::Identity),
            CommandKind::RequestFirmwareInfo => Some(Self::FirmwareInfo),
            CommandKind::RequestTelemetry => Some(Self::Telemetry),
            CommandKind::RequestBatteryInfo => Some(Self::BatteryInfo),
            CommandKind::RequestDiagnostics
            | CommandKind::RequestFaultHistory
            | CommandKind::RequestSettings
            | CommandKind::ResetTripMeter
            | CommandKind::GyroCalibration
            | CommandKind::SetSetting
            | CommandKind::SetLights
            | CommandKind::SetTaillight
            | CommandKind::SoundHorn
            | CommandKind::SetRawMotorCurrent => None,
        }
    }

    /// Returns the generic command kind correlated with this probe.
    #[must_use]
    pub const fn command_kind(self) -> CommandKind {
        match self {
            Self::Identity => CommandKind::RequestIdentity,
            Self::FirmwareInfo => CommandKind::RequestFirmwareInfo,
            Self::Telemetry => CommandKind::RequestTelemetry,
            Self::BatteryInfo => CommandKind::RequestBatteryInfo,
        }
    }
}

/// Family-specific request probe used by fixture records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolProbe {
    /// NOSFET/Veteran-family probe.
    Aero(AeroProbe),

    /// Begode/Falcon-family probe.
    Falcon(FalconProbe),
}

impl ProtocolProbe {
    /// Maps a protocol family and generic command kind into a protocol probe.
    ///
    /// # Errors
    ///
    /// Returns [`RequestFixtureError::UnsupportedCommand`] when the command is
    /// unsupported by the selected family.
    pub fn from_family_command(
        family: ProtocolFamily,
        command: CommandKind,
    ) -> Result<Self, RequestFixtureError> {
        match family {
            ProtocolFamily::VeteranLeaperkimNosfet => AeroProbe::from_command_kind(command)
                .map(Self::Aero)
                .ok_or(RequestFixtureError::UnsupportedCommand { family, command }),
            ProtocolFamily::BegodeGotway => FalconProbe::from_command_kind(command)
                .map(Self::Falcon)
                .ok_or(RequestFixtureError::UnsupportedCommand { family, command }),
            ProtocolFamily::Vesc | ProtocolFamily::Backfire | ProtocolFamily::Catalog(_) => {
                Err(RequestFixtureError::UnsupportedCommand { family, command })
            }
        }
    }

    /// Returns the protocol family that owns this probe.
    #[must_use]
    pub const fn family(self) -> ProtocolFamily {
        match self {
            Self::Aero(_) => ProtocolFamily::VeteranLeaperkimNosfet,
            Self::Falcon(_) => ProtocolFamily::BegodeGotway,
        }
    }

    /// Returns the generic command kind correlated with this probe.
    #[must_use]
    pub const fn command_kind(self) -> CommandKind {
        match self {
            Self::Aero(probe) => probe.command_kind(),
            Self::Falcon(probe) => probe.command_kind(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_maps_supported_commands_and_rejects_unsupported_ones() {
        assert_eq!(
            ProtocolProbe::from_family_command(
                ProtocolFamily::VeteranLeaperkimNosfet,
                CommandKind::RequestTelemetry,
            ),
            Ok(ProtocolProbe::Aero(AeroProbe::Telemetry))
        );
        assert_eq!(
            ProtocolProbe::from_family_command(
                ProtocolFamily::BegodeGotway,
                CommandKind::RequestIdentity
            ),
            Ok(ProtocolProbe::Falcon(FalconProbe::Identity))
        );
        assert!(matches!(
            ProtocolProbe::from_family_command(
                ProtocolFamily::VeteranLeaperkimNosfet,
                CommandKind::SetLights
            ),
            Err(RequestFixtureError::UnsupportedCommand {
                family: ProtocolFamily::VeteranLeaperkimNosfet,
                command: CommandKind::SetLights,
            })
        ));
        assert!(matches!(
            ProtocolProbe::from_family_command(
                ProtocolFamily::BegodeGotway,
                CommandKind::RequestDiagnostics
            ),
            Err(RequestFixtureError::UnsupportedCommand {
                family: ProtocolFamily::BegodeGotway,
                command: CommandKind::RequestDiagnostics,
            })
        ));
    }
}
