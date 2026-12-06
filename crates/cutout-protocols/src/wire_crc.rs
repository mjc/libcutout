//! Shared, allocation-free checksum and CRC primitives for PEV wire protocols.

use crc::{Algorithm, CRC_16_IBM_3740, CRC_16_MODBUS, CRC_16_XMODEM, Crc};

const XMODEM: Crc<u16> = Crc::<u16>::new(&CRC_16_XMODEM);
const MODBUS: Crc<u16> = Crc::<u16>::new(&CRC_16_MODBUS);
const CCITT_FALSE: Crc<u16> = Crc::<u16>::new(&CRC_16_IBM_3740);

/// `FarDriver` CRC-16: reflected polynomial `0xA001` (`0x8005`), reflected shift-register init `0x7F3C`, xorout `0x0000`.
///
/// The `crc` crate expects `init` in non-reflected bit order when `refin = true`,
/// so `0x7f3c_u16.reverse_bits()` (`0x3cfe`) produces the exact `0x7F3C` shift-register seed.
const FARDRIVER_ALGORITHM: Algorithm<u16> = Algorithm {
    width: 16,
    poly: 0x8005,
    init: 0x7f3c_u16.reverse_bits(),
    refin: true,
    refout: true,
    xorout: 0x0000,
    check: 0x0000,
    residue: 0x0000,
};

const FARDRIVER: Crc<u16> = Crc::<u16>::new(&FARDRIVER_ALGORITHM);

/// Computes CRC-16/XMODEM (poly `0x1021`, init `0x0000`, non-reflected, xorout `0x0000`).
///
/// Used by VESC UART frames and CRC-bearing `KingSong` frames.
#[must_use]
pub(crate) fn crc16_xmodem(bytes: &[u8]) -> u16 {
    XMODEM.checksum(bytes)
}

/// Computes CRC-16/MODBUS (reflected poly `0xA001`, init `0xFFFF`, xorout `0x0000`).
///
/// Used by Backfire, Zydtech, Tenways, Tuya BLE, Daly BMS, and ANT BMS.
#[must_use]
pub(crate) fn crc16_modbus(bytes: &[u8]) -> u16 {
    MODBUS.checksum(bytes)
}

/// Computes CRC-16/MODBUS encoded little-endian (`[low, high]`) on the wire.
///
/// Used by Backfire, Zydtech, Daly BMS, ANT BMS, and Tenways TX frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn crc16_modbus_le_bytes(bytes: &[u8]) -> [u8; 2] {
    crc16_modbus(bytes).to_le_bytes()
}

/// Computes CRC-16/MODBUS encoded big-endian (`[high, low]`) on the wire.
///
/// Used by Tenways RX frames and Tuya BLE inner payloads.
#[must_use]
#[allow(dead_code)]
pub(crate) fn crc16_modbus_be_bytes(bytes: &[u8]) -> [u8; 2] {
    crc16_modbus(bytes).to_be_bytes()
}

/// Computes CRC-16/CCITT-FALSE (poly `0x1021`, init `0xFFFF`, non-reflected, xorout `0x0000`).
///
/// Used by Specialized Turbo TCX2+ frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn crc16_ccitt_false(bytes: &[u8]) -> u16 {
    CCITT_FALSE.checksum(bytes)
}

/// Computes the `FarDriver` 16-bit CRC (reflected poly `0xA001`, init `0x7F3C`, xorout `0x0000`).
///
/// Used by `FarDriver` 16-byte controller telemetry frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn crc16_fardriver(bytes: &[u8]) -> u16 {
    FARDRIVER.checksum(bytes)
}

/// Computes CRC-32/IEEE (ISO-HDLC / Ethernet).
///
/// Used by Veteran/LeaperKim/NOSFET long frames and Zero Motorcycles Gen3 frames.
#[must_use]
pub(crate) fn crc32_ieee(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

/// Computes the bitwise-complement 16-bit wrapping byte sum (`(!sum) & 0xFFFF`).
///
/// Used by classic Xiaomi M365, Ninebot One, Ninebot ES/Max, and XBOT frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn complemented_sum16(bytes: &[u8]) -> u16 {
    let sum = bytes
        .iter()
        .fold(0_u16, |acc, &byte| acc.wrapping_add(u16::from(byte)));
    !sum
}

/// Computes the two's-complement 16-bit wrapping byte sum (`0u16.wrapping_sub(sum)`).
///
/// Used by JBD / Xiaoxiang / LLT standalone BMS frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn twos_complement_sum16(bytes: &[u8]) -> u16 {
    let sum = bytes
        .iter()
        .fold(0_u16, |acc, &byte| acc.wrapping_add(u16::from(byte)));
    0_u16.wrapping_sub(sum)
}

/// Computes the wrapping 8-bit sum of all bytes (`sum mod 256`).
///
/// Used by LENZOD, Greenway BMS, JK/Jikong BMS, `InMotion` V1, and NAVEE frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn sum8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0_u8, |acc, &byte| acc.wrapping_add(byte))
}

/// Computes the bytewise XOR across all bytes.
///
/// Used by `InMotion` V2 and Fiido frames.
#[must_use]
#[allow(dead_code)]
pub(crate) fn xor8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0_u8, |acc, &byte| acc ^ byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_check_vectors_match_specifications() {
        assert_eq!(crc16_xmodem(b""), 0x0000);
        assert_eq!(crc16_xmodem(b"123456789"), 0x31c3);

        assert_eq!(crc16_modbus(b""), 0xffff);
        assert_eq!(crc16_modbus(b"123456789"), 0x4b37);
        assert_eq!(crc16_modbus_le_bytes(b"123456789"), [0x37, 0x4b]);
        assert_eq!(crc16_modbus_be_bytes(b"123456789"), [0x4b, 0x37]);

        assert_eq!(crc16_ccitt_false(b""), 0xffff);
        assert_eq!(crc16_ccitt_false(b"123456789"), 0x29b1);

        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);

        assert_eq!(complemented_sum16(b""), 0xffff);
        assert_eq!(twos_complement_sum16(b""), 0x0000);
        assert_eq!(sum8(b""), 0x00);
        assert_eq!(xor8(b""), 0x00);
    }

    #[test]
    fn real_protocol_golden_vectors_match_wire_bytes() {
        // Zydtech ePF-1 documented 25-byte response: CRC16/MODBUS LE over bytes 0..23 = 06 0C.
        let zydtech = hex_literal::hex!("af00190102300000000001700000180001100001100c02060c");
        assert_eq!(crc16_modbus_le_bytes(&zydtech[..23]), [0x06, 0x0c]);
        assert_eq!(crc16_modbus(&zydtech), 0x0000);

        // Backfire Zealot S 25-byte response: CRC16/MODBUS LE over bytes 0..23 = F4 88.
        let backfire = hex_literal::hex!("ac001901014600000000b8a700070000000100036e8000f488");
        assert_eq!(crc16_modbus_le_bytes(&backfire[..23]), [0xf4, 0x88]);
        assert_eq!(crc16_modbus(&backfire), 0x0000);

        // Classic Xiaomi M365 serial read: 55 AA 03 20 01 10 0E BD FF (checksum LE = BD FF).
        let m365 = hex_literal::hex!("55aa032001100ebdff");
        assert_eq!(complemented_sum16(&m365[2..7]).to_le_bytes(), [0xbd, 0xff]);

        // JBD BMS read basic info: DD A5 03 00 FF FD 77 (two's-complement sum over 03 00 = FF FD).
        let jbd = hex_literal::hex!("dda50300fffd77");
        assert_eq!(
            twos_complement_sum16(&jbd[2..4]).to_be_bytes(),
            [0xff, 0xfd]
        );

        // LENZOD status query: FF 55 01 00 55 (sum8 of FF 55 01 00 = 0x55).
        let lenzod = hex_literal::hex!("ff55010055");
        assert_eq!(sum8(&lenzod[..4]), 0x55);

        // Greenway BMS manufacturer read: 46 16 01 20 10 8D (sum8 of 46 16 01 20 10 = 0x8D).
        let greenway = hex_literal::hex!("46160120108d");
        assert_eq!(sum8(&greenway[..5]), 0x8d);

        // Tenways CGO600 query: 52 02 07 03 F3 6D 45 (TX uses CRC16/MODBUS LE over 52 02 07 03).
        let tenways_tx = hex_literal::hex!("52020703f36d45");
        assert_eq!(crc16_modbus_le_bytes(&tenways_tx[..4]), [0xf3, 0x6d]);

        // FarDriver CRC matches direct bit-by-bit reflected 0xA001 with init 0x7F3C.
        let sample = hex_literal::hex!("aa130102030405060708090a0b0c");
        let expected = sample.iter().fold(0x7f3c_u16, |crc, &byte| {
            (0..8).fold(crc ^ u16::from(byte), |crc, _| {
                if crc & 1 == 1 {
                    (crc >> 1) ^ 0xa001
                } else {
                    crc >> 1
                }
            })
        });
        assert_eq!(crc16_fardriver(&sample), expected);

        // Fiido XOR8 check: 46 64 55 01 02 -> 0x46 ^ 0x64 ^ 0x55 ^ 0x01 ^ 0x02 = 0x74.
        assert_eq!(xor8(&[0x46, 0x64, 0x55, 0x01, 0x02]), 0x74);
    }
}
