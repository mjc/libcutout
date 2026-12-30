use cutout_core::{
    Angle, BatteryCurrent, BatteryLevel, BatteryPagePayload, BatteryReadback, Distance, DutyCycle,
    Measured, Power, ReadOnlyResponse, Speed, Temperature, Voltage,
};

pub(crate) fn speed(value: i32) -> Measured<Speed> {
    Measured::reported(Speed::from_millimetres_per_second(value))
}

pub(crate) fn voltage(value: i32) -> Measured<Voltage> {
    Measured::reported(Voltage::from_millivolts(value))
}

pub(crate) fn battery_current(value: i32) -> Measured<BatteryCurrent> {
    Measured::reported(if value >= 0 {
        BatteryCurrent::current_out(value.unsigned_abs())
    } else {
        BatteryCurrent::current_in(value.unsigned_abs())
    })
}

pub(crate) fn temperature(value: i32) -> Measured<Temperature> {
    Measured::reported(Temperature::from_millicelsius(value))
}

pub(crate) fn power(value: i64) -> Measured<Power> {
    Measured::calculated(Power::from_milliwatts(value))
}

pub(crate) fn duty_cycle_permille(value: i16) -> Measured<DutyCycle> {
    Measured::reported(DutyCycle::from_permille(value))
}

pub(crate) fn distance(value: u64) -> Measured<Distance> {
    Measured::reported(Distance::from_millimetres(value))
}

pub(crate) fn angle_mdeg(value: i32) -> Measured<Angle> {
    Measured::reported(Angle::from_millidegrees(value))
}

pub(crate) fn level_estimated(value: u8) -> Measured<BatteryLevel> {
    Measured::estimated(BatteryLevel::from_percent(value))
}

pub(crate) fn battery_response(payload: BatteryPagePayload) -> ReadOnlyResponse {
    ReadOnlyResponse::Battery(BatteryReadback::available(payload))
}
