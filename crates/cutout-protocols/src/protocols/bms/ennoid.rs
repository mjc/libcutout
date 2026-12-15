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

use crate::NotificationBufferState;

use crate::gatt::{
    NORDIC_UART_NOTIFY_CHANNEL, NORDIC_UART_SERVICE_CHANNEL, NORDIC_UART_WRITE_CHANNEL,
};
use crate::protocols::bms::{
    MAX_STANDALONE_BMS_CELLS, MAX_STANDALONE_BMS_TEMPERATURES, StandaloneBmsSnapshot,
    current_from_positive_charge_milliamps,
};
use crate::protocols::vesc_float::{VescCustomFrameDecoder, encode_vesc_frame};
use crate::protocols::{ProtocolEndpointRole, ReadOnlyProtocolCodec, source_verified, wire};

/// Nordic UART service UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_SERVICE_CHANNEL: GattChannel = NORDIC_UART_SERVICE_CHANNEL;

/// Nordic UART notify characteristic UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_NOTIFY_CHANNEL: GattChannel = NORDIC_UART_NOTIFY_CHANNEL;

/// Nordic UART write characteristic UUID used by `ENNOID` / VESC-BMS BLE modules.
pub const ENNOID_WRITE_CHANNEL: GattChannel = NORDIC_UART_WRITE_CHANNEL;

/// VESC `COMM_BMS_GET_VALUES` opcode (`96` / `0x60`).
pub const VESC_COMM_BMS_GET_VALUES: u8 = 0x60;

const SUBSCRIBE_CHANNELS: &[GattChannel] = &[ENNOID_NOTIFY_CHANNEL];

/// Encodes the read-only VESC `COMM_BMS_GET_VALUES` (`0x60`) poll frame (`02 01 60 ... 03`).
#[must_use]
pub fn encode_bms_values_request() -> Vec<u8> {
    encode_vesc_frame(&[VESC_COMM_BMS_GET_VALUES]).unwrap_or_default()
}

/// Decodes a validated VESC `COMM_BMS_GET_VALUES` (`0x60`) payload into [`StandaloneBmsSnapshot`].
///
/// Follows `vedderb/vesc_bms_fw` (`commands.c`): `v_tot`/`v_charge`/`i_in`/`i_in_ic` are signed
/// big-endian `i32` scaled by `1e6` (µV/µA), `ah_cnt`/`wh_cnt` by `1e3`, cell voltages (`1e3`) and
/// temperatures (`1e2`) are `i16`, per-cell balancing states (`u8`) follow the cell array, and four
/// environmental `i16` values (`temp_ic`, `temp_pcb`, `hum_pcb`, `temp_cells_max`) precede `soc`/`soh`
/// (`i16` scaled by `1e3`).
#[must_use]
pub fn decode_bms_values(payload: &[u8]) -> Option<StandaloneBmsSnapshot> {
    if payload.first().copied() != Some(VESC_COMM_BMS_GET_VALUES) || payload.len() < 26 {
        return None;
    }
    let v_tot_uv = wire::be_i32(payload, 1)?;
    let _v_charge_uv = wire::be_i32(payload, 5)?;
    let i_in_ua = wire::be_i32(payload, 9)?;
    let _i_in_ic_ua = wire::be_i32(payload, 13)?;
    let _ah_cnt_mah = wire::be_i32(payload, 17)?;
    let _wh_cnt_mwh = wire::be_i32(payload, 21)?;
    let cell_count = usize::from(*payload.get(25)?);
    if cell_count > MAX_STANDALONE_BMS_CELLS {
        return None;
    }

    let mut pos = 26_usize;
    let mut snapshot = StandaloneBmsSnapshot {
        reported_series_cells: super::reported_series(cell_count),
        ..StandaloneBmsSnapshot::default()
    };
    if (0..500_000_000).contains(&v_tot_uv) {
        snapshot.pack_voltage = Some(Voltage::from_millivolts((v_tot_uv + 500) / 1_000));
    }
    if i_in_ua.saturating_abs() < 2_000_000_000 {
        // VESC-BMS i_in: positive = charging into pack, negative = discharging.
        let sign_offset = if i_in_ua >= 0 { 500 } else { -500 };
        let ma = (i_in_ua + sign_offset) / 1_000;
        snapshot.pack_current = Some(source_verified(current_from_positive_charge_milliamps(ma)));
    }

    for _ in 0..cell_count {
        let cell_mv = wire::be_i16(payload, pos)?;
        pos = pos.checked_add(2)?;
        snapshot.push_cell_slot(u16::try_from(cell_mv).unwrap_or(0));
    }
    snapshot.trim_trailing_empty_cell_slots();

    // Per-cell balancing flag (`u8` per cell) immediately precedes `temp_num`.
    pos = pos.checked_add(cell_count)?;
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

    // `temp_ic`, `temp_pcb`, `hum_pcb`, `temp_cells_max` (4 x be_i16 = 8 bytes), then `soc`, `soh` (be_i16 * 1e3).
    let suffix_pos = pos.checked_add(8)?;
    if let Some(soc_pm) = wire::be_i16(payload, suffix_pos)
        && (0..=1_000).contains(&soc_pm)
        && let Ok(pct) = u8::try_from((i32::from(soc_pm) + 5) / 10)
    {
        snapshot.soc = BatteryLevel::try_from_percent(pct);
    }
    if let Some(soh_pm) = wire::be_i16(payload, suffix_pos.saturating_add(2))
        && (0..=1_000).contains(&soh_pm)
        && let Ok(health_pct) = u8::try_from((i32::from(soh_pm) + 5) / 10)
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

    fn notification_buffer_state(&self) -> NotificationBufferState {
        self.decoder.buffer_state()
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
        self.decoder.feed_bytes(bytes, |payload| {
            if let Some(snapshot) = decode_bms_values(payload) {
                snapshot.emit_events(monotonic_ms, output);
            }
        });
    }

    fn poll_interval_ms(&self) -> Option<u64> {
        Some(2_000)
    }

    fn on_tick(&mut self, monotonic_ms: MonotonicTimestamp, output: &mut Vec<SessionOutput>) {
        self.encode_read_command(CommandKind::RequestBatteryInfo, monotonic_ms, output);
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
        for scaled in [
            75_600_000_i32,  // v_tot (75.6 V * 1e6)
            0_i32,           // v_charge
            -12_500_000_i32, // i_in (-12.5 A * 1e6)
            -12_500_000_i32, // i_in_ic
            1_200_i32,       // ah_cnt (1.2 Ah * 1e3)
            90_000_i32,      // wh_cnt (90.0 Wh * 1e3)
        ] {
            payload.extend_from_slice(&scaled.to_be_bytes());
        }
        payload.push(18); // 18S pack
        for i in 0_i16..18 {
            payload.extend_from_slice(&(4180 + i).to_be_bytes());
        }
        payload.extend(core::iter::repeat_n(0_u8, 18)); // 18 balancing flags (disabled)
        payload.push(2); // 2 temperature sensors
        payload.extend_from_slice(&2650_i16.to_be_bytes()); // 26.50 C
        payload.extend_from_slice(&2780_i16.to_be_bytes()); // 27.80 C
        payload.extend_from_slice(&2800_i16.to_be_bytes()); // temp_ic
        payload.extend_from_slice(&2700_i16.to_be_bytes()); // temp_pcb
        payload.extend_from_slice(&4500_i16.to_be_bytes()); // hum_pcb
        payload.extend_from_slice(&2780_i16.to_be_bytes()); // temp_cells_max
        payload.extend_from_slice(&880_i16.to_be_bytes()); // 88% SOC (0.88 * 1e3)
        payload.extend_from_slice(&990_i16.to_be_bytes()); // 99% SOH (0.99 * 1e3)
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
        assert!(matches!(
            events.first(),
            Some(cutout_core::DeviceEvent::Telemetry(delta))
                if delta.voltage.map(|v| v.value.as_millivolts()) == Some(75_600)
                    && delta.battery_level_reported.map(|b| b.value.as_percent()) == Some(88)
        ));
        assert_eq!(EnnoidBmsCodec::default().inherent_vehicle_kind(), None);
        assert_eq!(
            EnnoidBmsCodec::default().endpoint_role(),
            ProtocolEndpointRole::StandaloneBms
        );
    }
}
