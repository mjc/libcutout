use cutout_core::{
    DeviceActionId, DeviceActionRequest, DeviceActionStep, DeviceCommand, DeviceSettingValue,
    LightState, MonotonicTimestamp, RideOperatingState, SettingId,
};
use cutout_protocols::AeroSettingsSimulator;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut simulator = AeroSettingsSimulator::default();
    println!("model={}", AeroSettingsSimulator::registry_entry().model);
    println!(
        "gatt_fingerprints={:?}",
        AeroSettingsSimulator::gatt_fingerprints()
    );

    for (index, command) in scenario_commands().into_iter().enumerate() {
        let high_beam = match command {
            DeviceCommand::SetSetting {
                id: SettingId::HighBeam,
                ..
            } => true,
            _ => false,
        };
        let before = simulator.writes().len();
        let monotonic_ms = 10 + u64::try_from(index)?;
        let _ = simulator.issue(
            command,
            RideOperatingState::Parked,
            None,
            MonotonicTimestamp::new(monotonic_ms),
        );
        if high_beam {
            let _ = simulator.tick(MonotonicTimestamp::new(monotonic_ms + 1));
        }
        println!("command={command:?}");
        for write in &simulator.writes()[before..] {
            println!(
                "  write channel={:?} mode={:?} payload={}",
                write.channel,
                write.mode,
                hex::encode(write.payload.as_slice())
            );
        }
        println!("  readback={:?}", simulator.readback());
    }
    Ok(())
}

fn scenario_commands() -> [DeviceCommand; 21] {
    [
        setting(SettingId::TiltbackSpeed, DeviceSettingValue::Number(530)),
        setting(SettingId::PwmTiltback, DeviceSettingValue::Number(64)),
        setting(
            SettingId::SpeedAlarmThreshold,
            DeviceSettingValue::Number(560),
        ),
        setting(SettingId::PedalAngle, DeviceSettingValue::Number(-12)),
        setting(SettingId::RidingPreset, DeviceSettingValue::Choice(1)),
        setting(SettingId::PedalHardness, DeviceSettingValue::Number(64)),
        setting(SettingId::DisplayBrightness, DeviceSettingValue::Number(80)),
        setting(
            SettingId::BeeperVolumePercent,
            DeviceSettingValue::Number(40),
        ),
        setting(SettingId::DynamicAssist, DeviceSettingValue::Number(35)),
        setting(
            SettingId::PedalDipCompensation,
            DeviceSettingValue::Number(25),
        ),
        setting(SettingId::LateralTiltLimit, DeviceSettingValue::Number(55)),
        setting(SettingId::VoltageCorrection, DeviceSettingValue::Number(-5)),
        setting(SettingId::DisplayUnits, DeviceSettingValue::Choice(1)),
        setting(SettingId::HighSpeedMode, DeviceSettingValue::Boolean(true)),
        setting(
            SettingId::LowBatteryMode,
            DeviceSettingValue::Boolean(false),
        ),
        setting(SettingId::TransportMode, DeviceSettingValue::Boolean(true)),
        setting(
            SettingId::BrakeOverpressureAlarm,
            DeviceSettingValue::Number(110),
        ),
        DeviceCommand::InvokeAction(DeviceActionRequest {
            id: DeviceActionId::GyroCalibration,
            step: DeviceActionStep::Invoke,
        }),
        setting(SettingId::HighBeam, DeviceSettingValue::Boolean(true)),
        DeviceCommand::SetLights(LightState::On),
        DeviceCommand::InvokeAction(DeviceActionRequest {
            id: DeviceActionId::ResetTripMeter,
            step: DeviceActionStep::Invoke,
        }),
    ]
}

const fn setting(id: SettingId, value: DeviceSettingValue) -> DeviceCommand {
    DeviceCommand::SetSetting { id, value }
}
