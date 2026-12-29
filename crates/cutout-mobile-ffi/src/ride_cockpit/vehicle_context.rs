//! Vehicle-specific contextual telemetry selection for the Horizon Ride header.

use crate::{
    EbikeAssistLevelReading, MobileMonotonicMillisDto, MobileValueQualityDto, MobileValueSourceDto,
    MobileVehicleKindDto, TemperatureReading, ride_activity_work::telemetry_sample_is_fresh,
};

/// Vehicle-specific contextual telemetry reading selected for the Horizon Ride screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum MobileRideVehicleContextDto {
    /// Fresh, reported, known controller temperature in millicelsius.
    ControllerTemperature { value_millicelsius: i32 },
    /// Fresh, reported, known motor temperature in millicelsius.
    MotorTemperature { value_millicelsius: i32 },
    /// Fresh, reported, known e-bike assist level as reported by the vehicle.
    AssistLevel { level: u8 },
}

/// Candidate telemetry readings considered when selecting Horizon Ride vehicle context.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, uniffi::Record)]
pub struct MobileRideVehicleContextInputDto {
    pub controller_temperature: Option<TemperatureReading>,
    pub controller_temperature_observed_at_ms: Option<MobileMonotonicMillisDto>,
    pub motor_temperature: Option<TemperatureReading>,
    pub motor_temperature_observed_at_ms: Option<MobileMonotonicMillisDto>,
    pub ebike_assist_level: Option<EbikeAssistLevelReading>,
    pub ebike_assist_level_observed_at_ms: Option<MobileMonotonicMillisDto>,
}

fn qualified_assist_level(
    reading: Option<EbikeAssistLevelReading>,
    observed_at: Option<MobileMonotonicMillisDto>,
    now_ms: u64,
) -> Option<u8> {
    let reading = reading?;
    (reading.source == MobileValueSourceDto::Reported
        && reading.quality == MobileValueQualityDto::Known
        && telemetry_sample_is_fresh(Some(observed_at?.milliseconds), now_ms))
    .then_some(reading.value.value)
}

/// Selects the vehicle-specific contextual reading for the Horizon Ride header.
///
/// Electric unicycles show controller temperature. E-bikes show reported assist level.
/// E-motos prefer motor temperature and fall back to controller temperature.
/// Onewheels, e-skates, scooters, and unknown vehicles omit contextual readings.
/// Only reported, known-quality, fresh observations qualify; measured zero values are kept.
#[uniffi::export]
#[must_use]
pub fn mobile_project_ride_vehicle_context(
    vehicle_kind: MobileVehicleKindDto,
    input: Option<MobileRideVehicleContextInputDto>,
    now_ms: u64,
) -> Option<MobileRideVehicleContextDto> {
    let input = input?;
    let controller_temperature =
        || {
            super::qualified_temperature(
                input.controller_temperature,
                input.controller_temperature_observed_at_ms,
                now_ms,
            )
            .map(|value_millicelsius| {
                MobileRideVehicleContextDto::ControllerTemperature { value_millicelsius }
            })
        };
    let motor_temperature = || {
        super::qualified_temperature(
            input.motor_temperature,
            input.motor_temperature_observed_at_ms,
            now_ms,
        )
        .map(
            |value_millicelsius| MobileRideVehicleContextDto::MotorTemperature {
                value_millicelsius,
            },
        )
    };
    let assist_level = || {
        qualified_assist_level(
            input.ebike_assist_level,
            input.ebike_assist_level_observed_at_ms,
            now_ms,
        )
        .map(|level| MobileRideVehicleContextDto::AssistLevel { level })
    };

    match vehicle_kind {
        MobileVehicleKindDto::ElectricUnicycle => controller_temperature(),
        MobileVehicleKindDto::Ebike => assist_level(),
        MobileVehicleKindDto::Emoto => motor_temperature().or_else(controller_temperature),
        MobileVehicleKindDto::Onewheel
        | MobileVehicleKindDto::Eskate
        | MobileVehicleKindDto::Scooter
        | MobileVehicleKindDto::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EbikeAssistLevel, MobileVerificationStatusDto, Temperature};
    use cutout_ride_maps::TELEMETRY_FRESHNESS_MILLISECONDS;

    const ALL_VEHICLE_KINDS: [MobileVehicleKindDto; 7] = [
        MobileVehicleKindDto::Unknown,
        MobileVehicleKindDto::ElectricUnicycle,
        MobileVehicleKindDto::Onewheel,
        MobileVehicleKindDto::Scooter,
        MobileVehicleKindDto::Eskate,
        MobileVehicleKindDto::Ebike,
        MobileVehicleKindDto::Emoto,
    ];

    fn at(milliseconds: u64) -> MobileMonotonicMillisDto {
        MobileMonotonicMillisDto { milliseconds }
    }

    fn temp_reading(
        value: i32,
        source: MobileValueSourceDto,
        quality: MobileValueQualityDto,
        verification: MobileVerificationStatusDto,
    ) -> TemperatureReading {
        TemperatureReading {
            value: Temperature { value },
            source,
            quality,
            verification,
        }
    }

    fn assist_reading(
        value: u8,
        source: MobileValueSourceDto,
        quality: MobileValueQualityDto,
        verification: MobileVerificationStatusDto,
    ) -> EbikeAssistLevelReading {
        EbikeAssistLevelReading {
            value: EbikeAssistLevel { value },
            source,
            quality,
            verification,
        }
    }

    fn full_input(observed_at_ms: u64) -> MobileRideVehicleContextInputDto {
        MobileRideVehicleContextInputDto {
            controller_temperature: Some(temp_reading(
                41_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
                MobileVerificationStatusDto::Unverified,
            )),
            controller_temperature_observed_at_ms: Some(at(observed_at_ms)),
            motor_temperature: Some(temp_reading(
                62_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
                MobileVerificationStatusDto::Unverified,
            )),
            motor_temperature_observed_at_ms: Some(at(observed_at_ms)),
            ebike_assist_level: Some(assist_reading(
                2,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
                MobileVerificationStatusDto::Unverified,
            )),
            ebike_assist_level_observed_at_ms: Some(at(observed_at_ms)),
        }
    }

    #[test]
    fn missing_input_omits_context_for_all_vehicle_kinds() {
        for kind in ALL_VEHICLE_KINDS {
            assert_eq!(
                mobile_project_ride_vehicle_context(kind, None, 10_000),
                None,
                "{kind:?} must omit context when telemetry is absent"
            );
        }
    }

    #[test]
    fn selects_vehicle_specific_reading_for_every_vehicle_kind() {
        let input = Some(full_input(10_000));
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::ElectricUnicycle,
                input,
                10_000
            ),
            Some(MobileRideVehicleContextDto::ControllerTemperature {
                value_millicelsius: 41_000,
            })
        );
        assert_eq!(
            mobile_project_ride_vehicle_context(MobileVehicleKindDto::Ebike, input, 10_000),
            Some(MobileRideVehicleContextDto::AssistLevel { level: 2 })
        );
        assert_eq!(
            mobile_project_ride_vehicle_context(MobileVehicleKindDto::Emoto, input, 10_000),
            Some(MobileRideVehicleContextDto::MotorTemperature {
                value_millicelsius: 62_000,
            })
        );
        for kind in [
            MobileVehicleKindDto::Onewheel,
            MobileVehicleKindDto::Eskate,
            MobileVehicleKindDto::Scooter,
            MobileVehicleKindDto::Unknown,
        ] {
            assert_eq!(
                mobile_project_ride_vehicle_context(kind, input, 10_000),
                None,
                "{kind:?} must not borrow another vehicle type's context"
            );
        }
    }

    #[test]
    fn emoto_prefers_motor_temperature_and_falls_back_to_controller() {
        // Motor wins even when cooler than controller and when equal to zero.
        let mut cooler_motor = full_input(10_000);
        cooler_motor.motor_temperature = Some(temp_reading(
            0,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
            MobileVerificationStatusDto::HardwareVerified,
        ));
        cooler_motor.controller_temperature = Some(temp_reading(
            75_000,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
            MobileVerificationStatusDto::HardwareVerified,
        ));
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::Emoto,
                Some(cooler_motor),
                10_000
            ),
            Some(MobileRideVehicleContextDto::MotorTemperature {
                value_millicelsius: 0,
            })
        );

        // Missing, untimestamped, stale, future, non-reported, or inferred motor falls back to controller.
        assert_emoto_controller_fallback_cases();
    }

    fn assert_emoto_controller_fallback_cases() {
        for (label, input) in emoto_fallback_cases() {
            assert_eq!(
                mobile_project_ride_vehicle_context(
                    MobileVehicleKindDto::Emoto,
                    Some(input),
                    10_000
                ),
                Some(MobileRideVehicleContextDto::ControllerTemperature {
                    value_millicelsius: 41_000,
                }),
                "emoto must fall back to controller when motor is {label}"
            );
        }

        // Controller fallback also preserves a measured zero.
        let zero_controller = MobileRideVehicleContextInputDto {
            motor_temperature: None,
            motor_temperature_observed_at_ms: None,
            controller_temperature: Some(temp_reading(
                0,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Known,
                MobileVerificationStatusDto::Unverified,
            )),
            ..full_input(10_000)
        };
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::Emoto,
                Some(zero_controller),
                10_000
            ),
            Some(MobileRideVehicleContextDto::ControllerTemperature {
                value_millicelsius: 0,
            })
        );

        // Both ineligible returns None.
        let both_stale = full_input(10_000 - TELEMETRY_FRESHNESS_MILLISECONDS - 1);
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::Emoto,
                Some(both_stale),
                10_000
            ),
            None
        );
    }

    fn emoto_fallback_cases() -> [(&'static str, MobileRideVehicleContextInputDto); 7] {
        [
            (
                "missing",
                MobileRideVehicleContextInputDto {
                    motor_temperature: None,
                    motor_temperature_observed_at_ms: None,
                    ..full_input(10_000)
                },
            ),
            (
                "untimestamped",
                MobileRideVehicleContextInputDto {
                    motor_temperature_observed_at_ms: None,
                    ..full_input(10_000)
                },
            ),
            (
                "stale",
                MobileRideVehicleContextInputDto {
                    motor_temperature_observed_at_ms: Some(at(10_000
                        - TELEMETRY_FRESHNESS_MILLISECONDS
                        - 1)),
                    ..full_input(10_000)
                },
            ),
            (
                "future",
                MobileRideVehicleContextInputDto {
                    motor_temperature_observed_at_ms: Some(at(10_001)),
                    ..full_input(10_000)
                },
            ),
            (
                "calculated",
                MobileRideVehicleContextInputDto {
                    motor_temperature: Some(temp_reading(
                        90_000,
                        MobileValueSourceDto::Calculated,
                        MobileValueQualityDto::Known,
                        MobileVerificationStatusDto::Unverified,
                    )),
                    ..full_input(10_000)
                },
            ),
            (
                "estimated",
                MobileRideVehicleContextInputDto {
                    motor_temperature: Some(temp_reading(
                        90_000,
                        MobileValueSourceDto::Estimated,
                        MobileValueQualityDto::Known,
                        MobileVerificationStatusDto::Unverified,
                    )),
                    ..full_input(10_000)
                },
            ),
            (
                "inferred",
                MobileRideVehicleContextInputDto {
                    motor_temperature: Some(temp_reading(
                        90_000,
                        MobileValueSourceDto::Reported,
                        MobileValueQualityDto::Inferred,
                        MobileVerificationStatusDto::Unverified,
                    )),
                    ..full_input(10_000)
                },
            ),
        ]
    }

    #[test]
    fn euc_uses_only_qualified_controller_temperature_and_keeps_zero() {
        let mut input = full_input(10_000);
        input.controller_temperature = Some(temp_reading(
            0,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
            MobileVerificationStatusDto::Unverified,
        ));
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::ElectricUnicycle,
                Some(input),
                10_000
            ),
            Some(MobileRideVehicleContextDto::ControllerTemperature {
                value_millicelsius: 0,
            })
        );

        // Missing or ineligible controller must not fall back to motor temperature.
        let ineligible = MobileRideVehicleContextInputDto {
            controller_temperature: Some(temp_reading(
                70_000,
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Inferred,
                MobileVerificationStatusDto::Unverified,
            )),
            ..full_input(10_000)
        };
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::ElectricUnicycle,
                Some(ineligible),
                10_000
            ),
            None
        );

        let missing_controller = MobileRideVehicleContextInputDto {
            controller_temperature: None,
            controller_temperature_observed_at_ms: None,
            ..full_input(10_000)
        };
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::ElectricUnicycle,
                Some(missing_controller),
                10_000
            ),
            None
        );
    }

    #[test]
    fn ebike_uses_only_qualified_assist_level_and_keeps_zero() {
        let mut input = full_input(10_000);
        input.ebike_assist_level = Some(assist_reading(
            0,
            MobileValueSourceDto::Reported,
            MobileValueQualityDto::Known,
            MobileVerificationStatusDto::Unverified,
        ));
        assert_eq!(
            mobile_project_ride_vehicle_context(MobileVehicleKindDto::Ebike, Some(input), 10_000),
            Some(MobileRideVehicleContextDto::AssistLevel { level: 0 })
        );

        for (source, quality) in [
            (
                MobileValueSourceDto::Calculated,
                MobileValueQualityDto::Known,
            ),
            (
                MobileValueSourceDto::Estimated,
                MobileValueQualityDto::Known,
            ),
            (
                MobileValueSourceDto::Reported,
                MobileValueQualityDto::Inferred,
            ),
        ] {
            let mut bad = full_input(10_000);
            bad.ebike_assist_level = Some(assist_reading(
                3,
                source,
                quality,
                MobileVerificationStatusDto::Unverified,
            ));
            assert_eq!(
                mobile_project_ride_vehicle_context(MobileVehicleKindDto::Ebike, Some(bad), 10_000),
                None
            );
        }

        let mut untimestamped = full_input(10_000);
        untimestamped.ebike_assist_level_observed_at_ms = None;
        assert_eq!(
            mobile_project_ride_vehicle_context(
                MobileVehicleKindDto::Ebike,
                Some(untimestamped),
                10_000
            ),
            None
        );
    }

    #[test]
    fn freshness_window_is_inclusive_and_rejects_future_timestamps() {
        let observed_at = 10_000_u64;
        let boundary = observed_at + TELEMETRY_FRESHNESS_MILLISECONDS;
        let input = Some(full_input(observed_at));

        for (kind, expected) in [
            (
                MobileVehicleKindDto::ElectricUnicycle,
                Some(MobileRideVehicleContextDto::ControllerTemperature {
                    value_millicelsius: 41_000,
                }),
            ),
            (
                MobileVehicleKindDto::Ebike,
                Some(MobileRideVehicleContextDto::AssistLevel { level: 2 }),
            ),
            (
                MobileVehicleKindDto::Emoto,
                Some(MobileRideVehicleContextDto::MotorTemperature {
                    value_millicelsius: 62_000,
                }),
            ),
        ] {
            assert_eq!(
                mobile_project_ride_vehicle_context(kind, input, boundary),
                expected,
                "{kind:?} must remain fresh at the exact deadline"
            );
            assert_eq!(
                mobile_project_ride_vehicle_context(kind, input, boundary + 1),
                None,
                "{kind:?} must expire 1 ms past the deadline"
            );
            assert_eq!(
                mobile_project_ride_vehicle_context(kind, input, observed_at - 1),
                None,
                "{kind:?} must reject future timestamps"
            );
        }
    }
}
