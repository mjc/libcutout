use cutout_core::GattChannel;

/// Constructs a full 128-bit Bluetooth SIG base UUID (`0000xxxx-0000-1000-8000-00805f9b34fb`).
#[must_use]
pub const fn bluetooth_base_uuid(short: u16) -> GattChannel {
    let [hi, lo] = short.to_be_bytes();
    GattChannel::from_bytes([
        0x00, 0x00, hi, lo, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
    ])
}

/// Shared FFE0 service UUID used by supported EUC and Smart BMS protocol adapters.
pub const SHARED_FFE0_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xffe0);

/// Shared FFE1 data characteristic UUID used by supported EUC and Smart BMS protocol adapters.
pub const SHARED_FFE1_DATA_CHANNEL: GattChannel = bluetooth_base_uuid(0xffe1);

/// Shared FFF0 service UUID used by Daly and Greenway Smart BMS adapters.
pub const SHARED_FFF0_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xfff0);

/// Shared FFF1 notify/data characteristic UUID used by Daly and Greenway Smart BMS adapters.
pub const SHARED_FFF1_DATA_CHANNEL: GattChannel = bluetooth_base_uuid(0xfff1);

/// Shared FFF2 write characteristic UUID used by Daly Smart BMS adapters.
pub const SHARED_FFF2_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0xfff2);

/// Shared F1F0 service UUID used by Backfire and Zydtech/ePowerFun adapters.
pub const SHARED_F1F0_SERVICE_CHANNEL: GattChannel = bluetooth_base_uuid(0xf1f0);

/// Shared F1F1 write characteristic UUID under F1F0.
pub const SHARED_F1F1_WRITE_CHANNEL: GattChannel = bluetooth_base_uuid(0xf1f1);

/// Shared F1F2 telemetry notify characteristic UUID under F1F0.
pub const SHARED_F1F2_NOTIFY_CHANNEL: GattChannel = bluetooth_base_uuid(0xf1f2);

/// Nordic UART Service UUID (`6e400001-b5a3-f393-e0a9-e50e24dcca9e`).
pub const NORDIC_UART_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID (`6e400002-b5a3-f393-e0a9-e50e24dcca9e`).
pub const NORDIC_UART_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID (`6e400003-b5a3-f393-e0a9-e50e24dcca9e`).
pub const NORDIC_UART_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Capture-backed FFE0 service UUID for NOSFET/Veteran-family sessions.
pub const VETERAN_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// Capture-backed FFE1 data characteristic UUID for NOSFET/Veteran-family sessions.
pub const VETERAN_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

/// Source-backed FFE0 service UUID for Begode/Gotway-family sessions.
pub const BEGODE_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// Source-backed FFE1 data characteristic UUID for Begode/Gotway-family sessions.
pub const BEGODE_DATA_CHANNEL: GattChannel = SHARED_FFE1_DATA_CHANNEL;

/// Live BLE `FFE0` service UUID for `FarDriver` / `Nanjing` controller sessions.
pub const FARDRIVER_SERVICE_CHANNEL: GattChannel = SHARED_FFE0_SERVICE_CHANNEL;

/// Live BLE `FFEC` data characteristic UUID for `FarDriver` / `Nanjing` controller sessions.
pub const FARDRIVER_DATA_CHANNEL: GattChannel = bluetooth_base_uuid(0xffec);

/// Common Nordic UART write characteristic used by generic VESC BLE UART adapters.
pub const VESC_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// Common Nordic UART notify characteristic used by generic VESC BLE UART adapters.
pub const VESC_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_backed_channels_preserve_expected_bytes() {
        assert_eq!(
            VETERAN_SERVICE_CHANNEL.as_bytes(),
            [
                0x00, 0x00, 0xff, 0xe0, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
                0x34, 0xfb,
            ]
        );
        assert_eq!(
            VETERAN_DATA_CHANNEL.as_bytes(),
            [
                0x00, 0x00, 0xff, 0xe1, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
                0x34, 0xfb,
            ]
        );
        assert_eq!(BEGODE_SERVICE_CHANNEL, VETERAN_SERVICE_CHANNEL);
        assert_eq!(BEGODE_DATA_CHANNEL, VETERAN_DATA_CHANNEL);
        assert_eq!(VETERAN_SERVICE_CHANNEL, SHARED_FFE0_SERVICE_CHANNEL);
        assert_eq!(VETERAN_DATA_CHANNEL, SHARED_FFE1_DATA_CHANNEL);
        assert_eq!(
            FARDRIVER_DATA_CHANNEL.as_bytes(),
            [
                0x00, 0x00, 0xff, 0xec, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b,
                0x34, 0xfb,
            ]
        );
        assert_eq!(FARDRIVER_SERVICE_CHANNEL, SHARED_FFE0_SERVICE_CHANNEL);
        assert_ne!(FARDRIVER_DATA_CHANNEL, SHARED_FFE1_DATA_CHANNEL);
        assert_ne!(SHARED_FFE0_SERVICE_CHANNEL, SHARED_FFE1_DATA_CHANNEL);
        assert_ne!(VESC_WRITE_CHANNEL, VESC_NOTIFY_CHANNEL);
    }
}
