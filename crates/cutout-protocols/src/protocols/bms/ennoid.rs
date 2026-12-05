//! Clean-room, read-only `ENNOID` / VESC-BMS standalone Smart BMS protocol codec.
//!
//! Wire contract:
//! - Outer framing: standard VESC `02`/`03` UART frames + `CRC16/XMODEM` over Nordic UART
//!   (`6e400001-...`, write `0002`, notify `0003`).
//! - Inner payload: `COMM_BMS_GET_VALUES` (`0x60` / 96) carrying pack voltage, pack current,
//!   consumed/charged energy counters, up to 48 series cell voltages (`BE i16` in mV), up to 12
//!   temperature sensors (`BE i16` in `0.01 °C`), SOC, and SOH.
//! - Projects through [`StandaloneBmsSnapshot`] (`ProtocolEndpointRole::StandaloneBms`,
//!   `inherent_vehicle_kind() == None`).

use cutout_core::{
    BatteryLevel, Capabilities, CommandKind, GattChannel, MonotonicTimestamp, SessionOutput,
    Temperature, TransportAction, Voltage, WriteMode, WritePayload,
};

use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, MAX_STANDALONE_BMS_TEMPERATURES, StandaloneBmsSnapshot,
    current_from_positive_charge_milliamps,
};
use crate::protocols::vesc_float::{VescCustomFrameDecoder, encode_vesc_frame};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Nordic UART service UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_SERVICE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART notify characteristic UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_NOTIFY_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x03, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// Nordic UART write characteristic UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_WRITE_CHANNEL: GattChannel = GattChannel::from_bytes([
    0x6e, 0x40, 0x00, 0x02, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
]);

/// VESC `COMM_BMS_GET_VALUES` opcode (`96` / `0x60`).
pub const VESC_COMM_BMS_GET_VALUES: u8 = 0x60;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[ENNOID_NOTIFY_CHANNEL];

fn read_be_f32(bytes: &[u8], start: usize) -> Option<f32> {
    let value = f32::from_bits(wire::be_u32(bytes, start)?);
    value.is_finite().then_some(value)
}

/// Encodes the read-only VESC `COMM_BMS_GET_VALUES` (`0x60`) poll frame (`02 01 60 ... 03`).
#[must_use]
pub fn encode_bms_values_request() -> Vec<u8> {
    encode_vesc_frame(&[VESC_COMM_BMS_GET_VALUES]).unwrap_or_default()
}

/// Decodes a validated VESC `COMM_BMS_GET_VALUES` (`0x60`) payload into [`StandaloneBmsSnapshot`].
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "bounded finite floats rounded into fixed-point BMS telemetry units"
)]
pub fn decode_bms_values(payload: &[u8]) -> Option<StandaloneBmsSnapshot> {
    if payload.first().copied() != Some(VESC_COMM_BMS_GET_VALUES) || payload.len() < 26 {
        return None;
    }
    let v_tot = read_be_f32(payload, 1)?;
    let _v_charge = read_be_f32(payload, 5)?;
    let i_in = read_be_f32(payload, 9)?;
    let _i_in_ic = read_be_f32(payload, 13)?;
    let _ah_cnt = read_be_f32(payload, 17)?;
    let _wh_cnt = read_be_f32(payload, 21)?;
    let cell_count = usize::from(*payload.get(25)?);
    if cell_count > MAX_STANDALONE_BMS_CELLS {
        return None;
    }

    let mut pos = 26_usize;
    let mut snapshot = StandaloneBmsSnapshot::default();
    if (0.0..500.0).contains(&v_tot) {
        snapshot.pack_voltage = Some(Voltage::from_millivolts((v_tot * 1_000.0).round() as i32));
    }
    if i_in.abs() < 2_000.0 {
        // VESC-BMS i_in: positive = charging into pack, negative = discharging.
        let ma = (i_in * 1_000.0).round() as i32;
        snapshot.pack_current = Some(source_verified(current_from_positive_charge_milliamps(ma)));
    }

    for _ in 0..cell_count {
        let cell_mv = wire::be_i16(payload, pos)?;
        pos = pos.checked_add(2)?;
        if cell_mv > 0 {
            let _ = snapshot
                .cell_voltages
                .try_push(Voltage::from_millivolts(i32::from(cell_mv)));
        }
    }

    let temp_count = usize::from(*payload.get(pos)?);
    pos = pos.checked_add(1)?;
    if temp_count > MAX_STANDALONE_BMS_TEMPERATURES {
        return None;
    }
    for _ in 0..temp_count {
        let centi_c = wire::be_i16(payload, pos)?;
        pos = pos.checked_add(2)?;
        let _ = snapshot
            .temperatures
            .try_push(Temperature::from_millicelsius(
                i32::from(centi_c).saturating_mul(10),
            ));
    }

    // Optional trailing SOC and SOH floats (0.0..=1.0).
    if let Some(soc_frac) = read_be_f32(payload, pos)
        && (0.0..=1.0).contains(&soc_frac)
        && let Ok(pct) = u8::try_from((soc_frac * 100.0).round() as i32)
    {
        snapshot.soc = BatteryLevel::try_from_percent(pct);
    }
    if let Some(soh_frac) = read_be_f32(payload, pos.saturating_add(4))
        && (0.0..=1.0).contains(&soh_frac)
        && let Ok(health_pct) = u8::try_from((soh_frac * 100.0).round() as i32)
    {
        snapshot.soh_percent = Some(health_pct);
    }

    snapshot.has_any_measurement().then_some(snapshot)
}

/// Read-only `ENNOID` / VESC-BMS standalone Smart BMS codec.
#[derive(Clone, Debug, Default)]
pub struct EnnoidBmsCodec {
    decoder: VescCustomFrameDecoder,
}

impl ReadOnlyProtocolCodec for EnnoidBmsCodec {
    fn protocol_id(&self) -> &'static str {
        "ennoid-vesc-bms"
    }

    fn display_name(&self) -> &'static str {
        "ENNOID / VESC-BMS Standalone BMS"
    }

    fn endpoint_role(&self) -> ProtocolEndpointRole {
        ProtocolEndpointRole::StandaloneBms
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::from_supported_commands([CommandKind::RequestBatteryInfo])
    }

    fn subscribe_channels(&self) -> &'static [GattChannel] {
        SUBSCRIBE_CHANNELS
    }

    fn reset(&mut self) {
        self.decoder.reset();
    }

    fn ingest_notification(
        &mut self,
        channel: GattChannel,
        _service: Option<GattChannel>,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if channel != ENNOID_NOTIFY_CHANNEL {
            return;
        }
        for payload in self.decoder.push(bytes) {
            if let Some(snapshot) = decode_bms_values(&payload) {
                snapshot.emit_events(monotonic_ms, output);
            }
        }
    }

    fn encode_read_command(
        &mut self,
        kind: CommandKind,
        _at: MonotonicTimestamp,
        output: &mut Vec<SessionOutput>,
    ) {
        if kind == CommandKind::RequestBatteryInfo {
            let raw = encode_bms_values_request();
            if let Ok(bytes) = WritePayload::try_from_slice(&raw) {
                output.push(SessionOutput::Transport(TransportAction::Write {
                    channel: ENNOID_WRITE_CHANNEL,
                    mode: WriteMode::WithoutResponse,
                    bytes,
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::assert_streaming_codec_matrix;

    fn sample_ennoid_frame() -> Vec<u8> {
        let mut payload = vec![VESC_COMM_BMS_GET_VALUES];
        for f in [75.6_f32, 0.0_f32, -12.5_f32, -12.5_f32, 1.2_f32, 90.0_f32] {
            payload.extend_from_slice(&f.to_be_bytes());
        }
        payload.push(18); // 18S pack
        for i in 0_i16..18 {
            payload.extend_from_slice(&(4180 + i).to_be_bytes());
        }
        payload.push(2); // 2 temperature sensors
        payload.extend_from_slice(&2650_i16.to_be_bytes()); // 26.50 C
        payload.extend_from_slice(&2780_i16.to_be_bytes()); // 27.80 C
        payload.extend_from_slice(&0.88_f32.to_be_bytes()); // 88% SOC
        payload.extend_from_slice(&0.99_f32.to_be_bytes()); // 99% SOH
        encode_vesc_frame(&payload).expect("encode ennoid")
    }

    #[test]
    fn ennoid_vesc_bms_passes_streaming_matrix_and_emits_18s_cells() {
        let valid = sample_ennoid_frame();
        let mut corrupt = valid.clone();
        let crc_idx = corrupt.len() - 2;
        corrupt[crc_idx] ^= 0x01;

        let events = assert_streaming_codec_matrix::<EnnoidBmsCodec>(
            ENNOID_NOTIFY_CHANNEL,
            Some(ENNOID_SERVICE_CHANNEL),
            &valid,
            &corrupt,
        );
        // 1 Telemetry + 1 Raw page + 2 Cell pages (15 + 3) + 1 Temperature page = 5 events
        assert_eq!(events.len(), 5);
        assert_eq!(EnnoidBmsCodec::default().inherent_vehicle_kind(), None);
        assert_eq!(
            EnnoidBmsCodec::default().endpoint_role(),
            ProtocolEndpointRole::StandaloneBms
        );
    }
}
