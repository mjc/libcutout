//! Static catalog of all registered read-only PEV protocol families.
//!
//! Every entry in [`PROTOCOL_DESCRIPTORS`] provides uniform metadata, full 128-bit
//! GATT service/characteristic bindings, endpoint role, inherent `VehicleKind` (if any),
//! honest [`VerificationStatus::SourceVerified`] provenance, and both bare
//! [`ProtocolSession`] and `HostSession`-backed [`crate::protocols::CatalogProtocolSession`]
//! constructors without central enum fan-out. Active request-response protocols with
//! undocumented or non-passive startup (`mahle-ebikemotion`) require explicit selection or active
//! host queries before live telemetry streams arrive; `fardriver` binds the live
//! `(0xFFE0, 0xFFEC)` stream while alternate dongle UUID variants remain capture-gated.

use cutout_core::{Capabilities, GattChannel, ProtocolSession, VehicleKind, VerificationStatus};

use crate::protocols::{
    CatalogSessionBackend, GenericReadOnlySession, ProtocolDescriptor, ProtocolEndpointRole,
    ProtocolId, ReadOnlyProtocolCodec,
    ble_cycling::{
        BLE_BATTERY_LEVEL_CHANNEL, BLE_BATTERY_SERVICE_CHANNEL, BLE_CPS_MEASUREMENT_CHANNEL,
        BLE_CPS_SERVICE_CHANNEL, BLE_CSC_MEASUREMENT_CHANNEL, BLE_CSC_SERVICE_CHANNEL,
        BLE_FTMS_INDOOR_BIKE_CHANNEL, BLE_FTMS_SERVICE_CHANNEL, BleCyclingSensorCodec,
    },
    bms::{
        ant::{ANT_DATA_CHANNEL, ANT_SERVICE_CHANNEL, AntBmsCodec},
        daly::{DALY_NOTIFY_CHANNEL, DALY_SERVICE_CHANNEL, DALY_WRITE_CHANNEL, DalyBmsCodec},
        ennoid::{
            ENNOID_NOTIFY_CHANNEL, ENNOID_SERVICE_CHANNEL, ENNOID_WRITE_CHANNEL, EnnoidBmsCodec,
        },
        greenway::{GREENWAY_DATA_CHANNEL, GREENWAY_SERVICE_CHANNEL, GreenwayBmsCodec},
        jbd::{JBD_NOTIFY_CHANNEL, JBD_SERVICE_CHANNEL, JBD_WRITE_CHANNEL, JbdBmsCodec},
        jikong::{JIKONG_DATA_CHANNEL, JIKONG_SERVICE_CHANNEL, JikongBmsCodec},
    },
    bosch_ldi::{BOSCH_LDI_NOTIFY_CHANNEL, BOSCH_LDI_SERVICE_CHANNEL, BoschLdiCodec},
    bridges::robogotchi::{
        ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL, ROBOGOTCHI_LOGGER_WRITE_CHANNEL,
        ROBOGOTCHI_SERVICE_CHANNEL, RobogotchiCodec,
    },
    cowboy::{COWBOY_NOTIFY_CHANNEL, COWBOY_SERVICE_CHANNEL, CowboyCodec},
    fardriver::{FARDRIVER_DATA_CHANNEL, FARDRIVER_SERVICE_CHANNEL, FarDriverCodec},
    fiido::{
        FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_ADULT_SERVICE_CHANNEL, FIIDO_ADULT_WRITE_CHANNEL,
        FIIDO_AIR_NOTIFY_CHANNEL, FIIDO_AIR_SERVICE_CHANNEL, FIIDO_AIR_WRITE_CHANNEL, FiidoCodec,
    },
    inmotion_v1::{
        INMOTION_V1_NOTIFY_CHANNEL, INMOTION_V1_NOTIFY_SERVICE, INMOTION_V1_WRITE_CHANNEL,
        INMOTION_V1_WRITE_SERVICE, InMotionV1Codec,
    },
    inmotion_v2::{
        INMOTION_V2_NOTIFY_CHANNEL, INMOTION_V2_SERVICE_CHANNEL, INMOTION_V2_WRITE_CHANNEL,
        InMotionV2Codec,
    },
    kingsong::{KINGSONG_DATA_CHANNEL, KINGSONG_SERVICE_CHANNEL, KingSongCodec},
    lenzod::{LENZOD_NOTIFY_CHANNEL, LENZOD_SERVICE_CHANNEL, LENZOD_WRITE_CHANNEL, LenzodCodec},
    mahle::{MAHLE_NOTIFY_CHANNEL, MAHLE_WRITE_CHANNEL, MahleCodec},
    ninebot_es::{
        NINEBOT_ES_NOTIFY_CHANNEL, NINEBOT_ES_SERVICE_CHANNEL, NINEBOT_ES_WRITE_CHANNEL,
        NinebotEsCodec,
    },
    ninebot_one::{NINEBOT_ONE_DATA_CHANNEL, NINEBOT_ONE_SERVICE_CHANNEL, NinebotOneCodec},
    ninebot_z::{
        NINEBOT_Z_NOTIFY_CHANNEL, NINEBOT_Z_SERVICE_CHANNEL, NINEBOT_Z_WRITE_CHANNEL, NinebotZCodec,
    },
    onewheel_fm::{
        ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL, ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
        ONEWHEEL_FM_FIRMWARE_REV_CHANNEL, ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
        ONEWHEEL_FM_SERVICE_CHANNEL, ONEWHEEL_FM_TEMPERATURES_CHANNEL, OnewheelFmCodec,
    },
    shimano_steps::{
        SHIMANO_STEPS_NOTIFY_CHANNEL, SHIMANO_STEPS_SERVICE_CHANNEL, ShimanoStepsCodec,
    },
    stark_varg::{
        STARK_BATTERY_SERVICE, STARK_DRIVE_SERVICE, STARK_MAP_CHANNEL, STARK_SOC_CHANNEL,
        STARK_SPEED_RPM_CHANNEL, STARK_STATUS_CHANNEL, STARK_STATUS_SERVICE, StarkVargCodec,
    },
    tenways::{
        TENWAYS_NOTIFY_CHANNEL, TENWAYS_SERVICE_CHANNEL, TENWAYS_WRITE_CHANNEL, TenwaysCodec,
    },
    tuya_ble::{
        TUYA_A201_NOTIFY_CHANNEL, TUYA_A201_SERVICE_CHANNEL, TUYA_A201_WRITE_CHANNEL,
        TUYA_FD50_NOTIFY_CHANNEL, TUYA_FD50_SERVICE_CHANNEL, TUYA_FD50_WRITE_CHANNEL,
        TuyaBleTransportCodec,
    },
    vesc_float::{
        VESC_FLOAT_NOTIFY_CHANNEL, VESC_FLOAT_SERVICE_CHANNEL, VESC_FLOAT_WRITE_CHANNEL,
        VescFloatCodec,
    },
    xbot::{XBOT_NOTIFY_CHANNEL, XBOT_SERVICE_CHANNEL, XbotVariant3Codec},
    xiaomi_m365::{M365_NOTIFY_CHANNEL, M365_SERVICE_CHANNEL, M365_WRITE_CHANNEL, XiaomiM365Codec},
    zero_gen3::{
        ZERO_GEN3_CREDITS_NOTIFY_CHANNEL, ZERO_GEN3_CREDITS_WRITE_CHANNEL,
        ZERO_GEN3_DATA_NOTIFY_CHANNEL, ZERO_GEN3_DATA_WRITE_CHANNEL, ZERO_GEN3_MTU_NOTIFY_CHANNEL,
        ZERO_GEN3_MTU_WRITE_CHANNEL, ZERO_GEN3_SERVICE_CHANNEL, ZeroGen3Codec,
    },
    zydtech::{
        ZYDTECH_NOTIFY_CHANNEL, ZYDTECH_SERVICE_CHANNEL, ZYDTECH_WRITE_CHANNEL, ZydtechCodec,
    },
};

fn build_session<C: ReadOnlyProtocolCodec + Default + 'static>() -> Box<dyn ProtocolSession + Send>
{
    Box::new(GenericReadOnlySession::<C>::default())
}

fn build_backend<C: ReadOnlyProtocolCodec + Clone + Default + 'static>()
-> (Box<dyn CatalogSessionBackend>, Capabilities) {
    let codec = C::default();
    let capabilities = codec.capabilities();
    (Box::new(GenericReadOnlySession::new(codec)), capabilities)
}

const fn descriptor<C: ReadOnlyProtocolCodec + Clone + Default + 'static>(
    id: ProtocolId,
    display_name: &'static str,
    endpoint_role: ProtocolEndpointRole,
    inherent_vehicle_kind: Option<VehicleKind>,
    service_channels: &'static [GattChannel],
    notify_channels: &'static [GattChannel],
    write_channels: &'static [GattChannel],
) -> ProtocolDescriptor {
    descriptor_with_bindings::<C>(
        id,
        display_name,
        endpoint_role,
        inherent_vehicle_kind,
        service_channels,
        notify_channels,
        write_channels,
        &[],
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "Static table helper centralizes descriptor construction."
)]
const fn descriptor_with_bindings<C: ReadOnlyProtocolCodec + Clone + Default + 'static>(
    id: ProtocolId,
    display_name: &'static str,
    endpoint_role: ProtocolEndpointRole,
    inherent_vehicle_kind: Option<VehicleKind>,
    service_channels: &'static [GattChannel],
    notify_channels: &'static [GattChannel],
    write_channels: &'static [GattChannel],
    notify_bindings: &'static [(GattChannel, GattChannel)],
) -> ProtocolDescriptor {
    ProtocolDescriptor {
        id,
        display_name,
        endpoint_role,
        inherent_vehicle_kind,
        service_channels,
        notify_channels,
        write_channels,
        notify_bindings,
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<C>,
        construct_backend: build_backend::<C>,
    }
}

/// Static catalog of all 30 registered read-only PEV, BMS, cycling sensor, and bridge codecs.
pub const PROTOCOL_DESCRIPTORS: &[ProtocolDescriptor] = &[
    // --- Standalone Smart BMS (6) ---
    descriptor::<JbdBmsCodec>(
        ProtocolId::JBD_BMS,
        "JBD / Xiaoxiang Smart BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[JBD_SERVICE_CHANNEL],
        &[JBD_NOTIFY_CHANNEL],
        &[JBD_WRITE_CHANNEL],
    ),
    descriptor::<DalyBmsCodec>(
        ProtocolId::DALY_BMS,
        "Daly / Sinowealth Smart BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[DALY_SERVICE_CHANNEL],
        &[DALY_NOTIFY_CHANNEL],
        &[DALY_WRITE_CHANNEL],
    ),
    descriptor::<JikongBmsCodec>(
        ProtocolId::JIKONG_BMS,
        "JK / Jikong Smart BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[JIKONG_SERVICE_CHANNEL],
        &[JIKONG_DATA_CHANNEL],
        &[JIKONG_DATA_CHANNEL],
    ),
    descriptor::<AntBmsCodec>(
        ProtocolId::ANT_BMS,
        "ANT Smart BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[ANT_SERVICE_CHANNEL],
        &[ANT_DATA_CHANNEL],
        &[ANT_DATA_CHANNEL],
    ),
    descriptor::<GreenwayBmsCodec>(
        ProtocolId::GREENWAY_BMS,
        "Greenway Smart BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[GREENWAY_SERVICE_CHANNEL],
        &[GREENWAY_DATA_CHANNEL],
        &[GREENWAY_DATA_CHANNEL],
    ),
    descriptor::<EnnoidBmsCodec>(
        ProtocolId::ENNOID_VESC_BMS,
        "ENNOID / VESC-BMS Standalone BMS",
        ProtocolEndpointRole::StandaloneBms,
        None,
        &[ENNOID_SERVICE_CHANNEL],
        &[ENNOID_NOTIFY_CHANNEL],
        &[ENNOID_WRITE_CHANNEL],
    ),
    // --- Electric Unicycles (5) ---
    descriptor::<KingSongCodec>(
        ProtocolId::KINGSONG,
        "KingSong EUC",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::ElectricUnicycle),
        &[KINGSONG_SERVICE_CHANNEL],
        &[KINGSONG_DATA_CHANNEL],
        &[KINGSONG_DATA_CHANNEL],
    ),
    descriptor::<InMotionV2Codec>(
        ProtocolId::INMOTION_V2,
        "InMotion V2 EUC",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::ElectricUnicycle),
        &[INMOTION_V2_SERVICE_CHANNEL],
        &[INMOTION_V2_NOTIFY_CHANNEL],
        &[INMOTION_V2_WRITE_CHANNEL],
    ),
    descriptor_with_bindings::<InMotionV1Codec>(
        ProtocolId::INMOTION_V1,
        "InMotion V1 Legacy EUC",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::ElectricUnicycle),
        &[INMOTION_V1_NOTIFY_SERVICE, INMOTION_V1_WRITE_SERVICE],
        &[INMOTION_V1_NOTIFY_CHANNEL],
        &[INMOTION_V1_WRITE_CHANNEL],
        &[(INMOTION_V1_NOTIFY_SERVICE, INMOTION_V1_NOTIFY_CHANNEL)],
    ),
    descriptor::<NinebotOneCodec>(
        ProtocolId::NINEBOT_ONE,
        "Ninebot One EUC",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::ElectricUnicycle),
        &[NINEBOT_ONE_SERVICE_CHANNEL],
        &[NINEBOT_ONE_DATA_CHANNEL],
        &[NINEBOT_ONE_DATA_CHANNEL],
    ),
    descriptor::<NinebotZCodec>(
        ProtocolId::NINEBOT_Z,
        "Ninebot One Z EUC",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::ElectricUnicycle),
        &[NINEBOT_Z_SERVICE_CHANNEL],
        &[NINEBOT_Z_NOTIFY_CHANNEL],
        &[NINEBOT_Z_WRITE_CHANNEL],
    ),
    // --- Onewheel & VESC Custom Balance (2) ---
    descriptor::<VescFloatCodec>(
        ProtocolId::VESC_FLOAT,
        "VESC Float Package",
        ProtocolEndpointRole::Controller,
        None,
        &[VESC_FLOAT_SERVICE_CHANNEL],
        &[VESC_FLOAT_NOTIFY_CHANNEL],
        &[VESC_FLOAT_WRITE_CHANNEL],
    ),
    descriptor::<OnewheelFmCodec>(
        ProtocolId::ONEWHEEL_FM_LEGACY,
        "Future Motion Onewheel Legacy GATT",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Onewheel),
        &[ONEWHEEL_FM_SERVICE_CHANNEL],
        &[
            ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
            ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
            ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            ONEWHEEL_FM_TEMPERATURES_CHANNEL,
        ],
        &[],
    ),
    // --- Electric Scooters (5) ---
    descriptor::<XiaomiM365Codec>(
        ProtocolId::XIAOMI_M365,
        "Xiaomi M365 Classic Scooter",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Scooter),
        &[M365_SERVICE_CHANNEL],
        &[M365_NOTIFY_CHANNEL],
        &[M365_WRITE_CHANNEL],
    ),
    descriptor::<NinebotEsCodec>(
        ProtocolId::NINEBOT_ES,
        "Ninebot ES / Max G30 Classic Scooter",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Scooter),
        &[NINEBOT_ES_SERVICE_CHANNEL],
        &[NINEBOT_ES_NOTIFY_CHANNEL],
        &[NINEBOT_ES_WRITE_CHANNEL],
    ),
    descriptor::<ZydtechCodec>(
        ProtocolId::ZYDTECH_EPF1,
        "Zydtech / ePowerFun ePF-1 Scooter",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Scooter),
        &[ZYDTECH_SERVICE_CHANNEL],
        &[ZYDTECH_NOTIFY_CHANNEL],
        &[ZYDTECH_WRITE_CHANNEL],
    ),
    descriptor::<LenzodCodec>(
        ProtocolId::LENZOD,
        "LENZOD Clone Scooter",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Scooter),
        &[LENZOD_SERVICE_CHANNEL],
        &[LENZOD_NOTIFY_CHANNEL],
        &[LENZOD_WRITE_CHANNEL],
    ),
    descriptor::<XbotVariant3Codec>(
        ProtocolId::XBOT_V3,
        "XBOT / LebiTEC Variant 3 Scooter",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Scooter),
        &[XBOT_SERVICE_CHANNEL],
        &[XBOT_NOTIFY_CHANNEL],
        &[],
    ),
    // --- Generic E-Skate Transport & BLE Bridges (2) ---
    descriptor::<TuyaBleTransportCodec>(
        ProtocolId::TUYA_BLE_TRANSPORT,
        "Tuya BLE Generic Transport",
        ProtocolEndpointRole::Controller,
        None,
        &[TUYA_FD50_SERVICE_CHANNEL, TUYA_A201_SERVICE_CHANNEL],
        &[TUYA_FD50_NOTIFY_CHANNEL, TUYA_A201_NOTIFY_CHANNEL],
        &[TUYA_FD50_WRITE_CHANNEL, TUYA_A201_WRITE_CHANNEL],
    ),
    descriptor::<RobogotchiCodec>(
        ProtocolId::ROBOGOTCHI_BRIDGE,
        "FreeSK8 / Robogotchi BLE Bridge",
        ProtocolEndpointRole::Bridge,
        None,
        &[ROBOGOTCHI_SERVICE_CHANNEL],
        &[ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL],
        &[ROBOGOTCHI_LOGGER_WRITE_CHANNEL],
    ),
    // --- Pedal Ebikes & Standard Cycling Sensors (7) ---
    descriptor_with_bindings::<BleCyclingSensorCodec>(
        ProtocolId::BLE_CYCLING_SENSORS,
        "Bluetooth SIG Cycling Sensors (CSC/CPS/FTMS/BAS)",
        ProtocolEndpointRole::CyclingSensor,
        None,
        &[
            BLE_CSC_SERVICE_CHANNEL,
            BLE_CPS_SERVICE_CHANNEL,
            BLE_FTMS_SERVICE_CHANNEL,
            BLE_BATTERY_SERVICE_CHANNEL,
        ],
        &[
            BLE_CSC_MEASUREMENT_CHANNEL,
            BLE_CPS_MEASUREMENT_CHANNEL,
            BLE_FTMS_INDOOR_BIKE_CHANNEL,
            BLE_BATTERY_LEVEL_CHANNEL,
        ],
        &[],
        &[
            (BLE_CSC_SERVICE_CHANNEL, BLE_CSC_MEASUREMENT_CHANNEL),
            (BLE_CPS_SERVICE_CHANNEL, BLE_CPS_MEASUREMENT_CHANNEL),
            (BLE_FTMS_SERVICE_CHANNEL, BLE_FTMS_INDOOR_BIKE_CHANNEL),
            (BLE_BATTERY_SERVICE_CHANNEL, BLE_BATTERY_LEVEL_CHANNEL),
        ],
    ),
    descriptor::<ShimanoStepsCodec>(
        ProtocolId::SHIMANO_STEPS,
        "Shimano STEPS / EW-EN100 Ebike",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[SHIMANO_STEPS_SERVICE_CHANNEL],
        &[SHIMANO_STEPS_NOTIFY_CHANNEL],
        &[],
    ),
    descriptor::<TenwaysCodec>(
        ProtocolId::TENWAYS_CGO600,
        "Tenways CGO600 Ebike",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[TENWAYS_SERVICE_CHANNEL],
        &[TENWAYS_NOTIFY_CHANNEL],
        &[TENWAYS_WRITE_CHANNEL],
    ),
    descriptor::<MahleCodec>(
        ProtocolId::MAHLE_EBIKEMOTION,
        "Mahle / ebikemotion Ebike",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[],
        &[MAHLE_NOTIFY_CHANNEL],
        &[MAHLE_WRITE_CHANNEL],
    ),
    descriptor::<BoschLdiCodec>(
        ProtocolId::BOSCH_LDI,
        "Bosch Smart System Official LDI",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[BOSCH_LDI_SERVICE_CHANNEL],
        &[BOSCH_LDI_NOTIFY_CHANNEL],
        &[],
    ),
    descriptor::<FiidoCodec>(
        ProtocolId::FIIDO_EBIKE,
        "Fiido Adult / Air Ebike",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[FIIDO_ADULT_SERVICE_CHANNEL, FIIDO_AIR_SERVICE_CHANNEL],
        &[FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL],
        &[FIIDO_ADULT_WRITE_CHANNEL, FIIDO_AIR_WRITE_CHANNEL],
    ),
    descriptor::<CowboyCodec>(
        ProtocolId::COWBOY_EBIKE,
        "Cowboy Ebike Dashboard",
        ProtocolEndpointRole::WholeVehicle,
        Some(VehicleKind::Ebike),
        &[COWBOY_SERVICE_CHANNEL],
        &[COWBOY_NOTIFY_CHANNEL],
        &[],
    ),
    // --- E-Motos & Aftermarket Controllers (3) ---
    descriptor_with_bindings::<StarkVargCodec>(
        ProtocolId::STARK_VARG,
        "Stark VARG E-Moto",
        ProtocolEndpointRole::WholeVehicle,
        None,
        &[
            STARK_BATTERY_SERVICE,
            STARK_DRIVE_SERVICE,
            STARK_STATUS_SERVICE,
        ],
        &[
            STARK_SOC_CHANNEL,
            STARK_SPEED_RPM_CHANNEL,
            STARK_MAP_CHANNEL,
            STARK_STATUS_CHANNEL,
        ],
        &[],
        &[
            (STARK_BATTERY_SERVICE, STARK_SOC_CHANNEL),
            (STARK_DRIVE_SERVICE, STARK_SPEED_RPM_CHANNEL),
            (STARK_DRIVE_SERVICE, STARK_MAP_CHANNEL),
            (STARK_STATUS_SERVICE, STARK_STATUS_CHANNEL),
        ],
    ),
    descriptor::<ZeroGen3Codec>(
        ProtocolId::ZERO_GEN3,
        "Zero Motorcycles Gen3 BLE",
        ProtocolEndpointRole::WholeVehicle,
        None,
        &[ZERO_GEN3_SERVICE_CHANNEL],
        &[
            ZERO_GEN3_DATA_NOTIFY_CHANNEL,
            ZERO_GEN3_CREDITS_NOTIFY_CHANNEL,
            ZERO_GEN3_MTU_NOTIFY_CHANNEL,
        ],
        &[
            ZERO_GEN3_DATA_WRITE_CHANNEL,
            ZERO_GEN3_CREDITS_WRITE_CHANNEL,
            ZERO_GEN3_MTU_WRITE_CHANNEL,
        ],
    ),
    descriptor::<FarDriverCodec>(
        ProtocolId::FARDRIVER,
        "FarDriver / Nanjing Controller",
        ProtocolEndpointRole::Controller,
        None,
        &[FARDRIVER_SERVICE_CHANNEL],
        &[FARDRIVER_DATA_CHANNEL],
        &[FARDRIVER_DATA_CHANNEL],
    ),
];

/// Looks up a registered protocol descriptor by its stable lowercase `id`.
#[must_use]
pub fn find_protocol_descriptor(id: &str) -> Option<&'static ProtocolDescriptor> {
    PROTOCOL_DESCRIPTORS.iter().find(|desc| desc.id == id)
}

/// Returns whether `id` parses an arbitrary BLE byte stream across arbitrary ATT chunk
/// boundaries (vs. discrete characteristic-packet protocols whose notifications never split mid-field).
#[must_use]
pub const fn catalog_supports_byte_stream_chunking(id: ProtocolId) -> bool {
    !matches_packet_framed_catalog_id(id)
}

const fn matches_packet_framed_catalog_id(id: ProtocolId) -> bool {
    match id {
        ProtocolId::ONEWHEEL_FM_LEGACY
        | ProtocolId::TUYA_BLE_TRANSPORT
        | ProtocolId::BLE_CYCLING_SENSORS
        | ProtocolId::SHIMANO_STEPS
        | ProtocolId::MAHLE_EBIKEMOTION
        | ProtocolId::BOSCH_LDI
        | ProtocolId::COWBOY_EBIKE
        | ProtocolId::STARK_VARG => true,
        _ => false,
    }
}

/// Iterates over all candidate protocol descriptors bound to `service` without allocating.
pub fn protocols_for_service(
    service: GattChannel,
) -> impl Iterator<Item = &'static ProtocolDescriptor> {
    PROTOCOL_DESCRIPTORS
        .iter()
        .filter(move |desc| desc.service_channels.contains(&service))
}

/// Iterates over all candidate protocol descriptors bound to `channel` without allocating.
pub fn protocols_for_notify_channel(
    channel: GattChannel,
) -> impl Iterator<Item = &'static ProtocolDescriptor> {
    PROTOCOL_DESCRIPTORS
        .iter()
        .filter(move |desc| desc.notify_channels.contains(&channel))
}

/// Iterates over all protocol descriptors matching `role` without allocating.
pub fn protocols_by_role(
    role: ProtocolEndpointRole,
) -> impl Iterator<Item = &'static ProtocolDescriptor> {
    PROTOCOL_DESCRIPTORS
        .iter()
        .filter(move |desc| desc.endpoint_role == role)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use cutout_core::{
        ControlRefusalReason, DeviceCommand, DeviceCommandDto, DeviceEvent, LightState,
        LightStateDto, MonotonicMillisDto, SessionInput, SessionInputDto, SessionOutput,
    };

    use super::*;
    use crate::protocols::CatalogProtocolSession;
    use crate::{NORDIC_UART_SERVICE_CHANNEL, SHARED_FFE0_SERVICE_CHANNEL};

    #[test]
    fn catalog_integrity_enforces_unique_ids_role_boundaries_and_read_only_refusal() {
        assert_eq!(PROTOCOL_DESCRIPTORS.len(), 30);

        let mut seen_ids = HashSet::new();
        for desc in PROTOCOL_DESCRIPTORS {
            let id_str = desc.id.as_str();
            assert_ne!(id_str.len(), 0);
            assert_ne!(desc.display_name.len(), 0);
            assert!(
                id_str
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "protocol id must be lowercase kebab-case: {id_str}"
            );
            assert!(
                seen_ids.insert(desc.id),
                "duplicate protocol descriptor id: {id_str}"
            );
            assert_eq!(
                desc.verification,
                VerificationStatus::SourceVerified,
                "protocol {id_str} must remain SourceVerified until hardware capture proves otherwise"
            );
            assert!(
                find_protocol_descriptor(id_str).is_some(),
                "lookup must resolve {id_str}"
            );

            // Standalone BMS, Controllers, Cycling Sensors, and Bridges MUST never infer VehicleKind.
            match desc.endpoint_role {
                ProtocolEndpointRole::StandaloneBms
                | ProtocolEndpointRole::Controller
                | ProtocolEndpointRole::CyclingSensor
                | ProtocolEndpointRole::Bridge => {
                    assert_eq!(
                        desc.inherent_vehicle_kind, None,
                        "non-whole-vehicle role {:?} ({id_str}) must not infer VehicleKind",
                        desc.endpoint_role
                    );
                }
                ProtocolEndpointRole::WholeVehicle => {}
            }

            // Bare ProtocolSession construction refuses write/control commands.
            let mut session = (desc.construct_session)();
            let mut out = Vec::new();
            session.handle(
                SessionInput::Command(DeviceCommand::SetLights(LightState::On)),
                &mut out,
            );
            assert!(
                out.iter().any(|item| matches!(
                    item,
                    SessionOutput::Event(DeviceEvent::ControlRefusal(refusal))
                        if refusal.reason == ControlRefusalReason::UnsupportedCommand
                )),
                "catalog session {id_str} must refuse write/control commands"
            );

            // HostSession-backed CatalogProtocolSession emits LinkUp and refuses writes via DeviceSessionStep.
            let mut hosted = desc.open_session();
            assert_eq!(hosted.protocol_id(), desc.id);
            let link_step = hosted.ingest_typed(&SessionInputDto::LinkUp {
                monotonic_ms: MonotonicMillisDto { milliseconds: 10 },
                max_write_len: None,
            });
            assert!(
                link_step
                    .outputs
                    .iter()
                    .any(|o| matches!(o, SessionOutput::Event(DeviceEvent::LinkUp(_)))),
                "catalog session {id_str} must emit DeviceEvent::LinkUp matching ReadOnlySession"
            );
            let cmd_step = hosted.ingest_typed(&SessionInputDto::Command(
                DeviceCommandDto::SetLights(LightStateDto::On),
            ));
            assert!(
                cmd_step.error.is_some(),
                "catalog session {id_str} must surface ControlRefusal in DeviceSessionStep.error"
            );
        }
        assert!(find_protocol_descriptor("nonexistent-protocol").is_none());
    }

    #[test]
    fn catalog_service_and_role_queries_match_shared_bindings() {
        let ffe0_ids: Vec<&str> = protocols_for_service(SHARED_FFE0_SERVICE_CHANNEL)
            .map(|d| d.id.as_str())
            .collect();
        assert!(ffe0_ids.contains(&"kingsong"));
        assert!(ffe0_ids.contains(&"jikong-bms"));
        assert!(ffe0_ids.contains(&"ant-bms"));
        assert!(ffe0_ids.contains(&"fardriver"));
        assert!(
            !ffe0_ids.contains(&"fiido-ebike"),
            "Fiido uses a vendor 128-bit UUID, never Bluetooth-base FFE0"
        );
        let fardriver = find_protocol_descriptor("fardriver").expect("fardriver descriptor");
        assert!(fardriver.allows_notify_pair(FARDRIVER_SERVICE_CHANNEL, FARDRIVER_DATA_CHANNEL));
        assert!(
            !fardriver
                .allows_notify_pair(SHARED_FFE0_SERVICE_CHANNEL, crate::SHARED_FFE1_DATA_CHANNEL)
        );

        let nus_ids: Vec<&str> = protocols_for_service(NORDIC_UART_SERVICE_CHANNEL)
            .map(|d| d.id.as_str())
            .collect();
        assert!(nus_ids.contains(&"inmotion-v2"));
        assert!(nus_ids.contains(&"xiaomi-m365"));
        assert!(nus_ids.contains(&"tenways-cgo600"));
        assert!(nus_ids.contains(&"robogotchi-bridge"));

        assert_eq!(
            protocols_by_role(ProtocolEndpointRole::StandaloneBms).count(),
            6
        );
        assert!(CatalogProtocolSession::by_id("kingsong").is_some());
        assert!(CatalogProtocolSession::by_id("does-not-exist").is_none());
    }

    #[test]
    fn core_protocol_id_table_matches_catalog_descriptors_one_to_one() {
        let core_ids: Vec<ProtocolId> = ProtocolId::known_slugs().collect();
        assert_eq!(core_ids.len(), PROTOCOL_DESCRIPTORS.len());
        for desc in PROTOCOL_DESCRIPTORS {
            let parsed = ProtocolId::from_known_slug(desc.id.as_str())
                .expect("every descriptor id is known to cutout-core");
            assert_eq!(parsed, desc.id);
            assert_eq!(parsed.display_name(), desc.display_name);
            assert_eq!(
                cutout_core::ProtocolFamily::parse_slug(desc.id.as_str()),
                Some(cutout_core::ProtocolFamily::Catalog(desc.id))
            );
        }
    }

    #[test]
    fn discovery_transport_services_cover_every_non_generic_catalog_service() {
        use cutout_core::BluetoothServiceUuid;

        use crate::protocols::{
            ble_cycling::BLE_BATTERY_SERVICE_CHANNEL, inmotion_v1::INMOTION_V1_WRITE_SERVICE,
        };

        let scanned = &BluetoothServiceUuid::DISCOVERY_TRANSPORT_SERVICES;
        assert!(
            !scanned
                .iter()
                .any(|u| *u.as_bytes() == BLE_BATTERY_SERVICE_CHANNEL.as_bytes()),
            "generic Battery Service 0x180F must stay excluded from transport scan filters"
        );
        for desc in PROTOCOL_DESCRIPTORS {
            for service in desc.service_channels {
                if *service == BLE_BATTERY_SERVICE_CHANNEL || *service == INMOTION_V1_WRITE_SERVICE
                {
                    continue;
                }
                assert!(
                    scanned.iter().any(|u| *u.as_bytes() == service.as_bytes()),
                    "protocol {} service {:?} missing from BluetoothServiceUuid::DISCOVERY_TRANSPORT_SERVICES",
                    desc.id.as_str(),
                    service
                );
            }
        }
    }
}
