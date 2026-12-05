//! Static catalog of all registered read-only PEV protocol families.
//!
//! Every entry in [`PROTOCOL_DESCRIPTORS`] provides uniform metadata, full 128-bit
//! GATT service/characteristic bindings, endpoint role, inherent `VehicleKind` (if any),
//! honest [`VerificationStatus::SourceVerified`] provenance, and a transport-independent
//! [`ProtocolSession`] constructor without central enum fan-out.

use cutout_core::{ProtocolSession, VehicleKind, VerificationStatus};

use crate::protocols::{
    GenericReadOnlySession, ProtocolDescriptor, ProtocolEndpointRole, ReadOnlyProtocolCodec,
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
    fardriver::FarDriverCodec,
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
    xbot::{XBOT_NOTIFY_CHANNEL, XBOT_SERVICE_CHANNEL, XbotCodec},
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

/// Static catalog of all 30 registered read-only PEV, BMS, cycling sensor, and bridge codecs.
pub const PROTOCOL_DESCRIPTORS: &[ProtocolDescriptor] = &[
    // --- Standalone Smart BMS (6) ---
    ProtocolDescriptor {
        id: "jbd-bms",
        display_name: "JBD / Xiaoxiang Smart BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[JBD_SERVICE_CHANNEL],
        notify_channels: &[JBD_NOTIFY_CHANNEL],
        write_channels: &[JBD_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<JbdBmsCodec>,
    },
    ProtocolDescriptor {
        id: "daly-bms",
        display_name: "Daly / Sinowealth Smart BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[DALY_SERVICE_CHANNEL],
        notify_channels: &[DALY_NOTIFY_CHANNEL],
        write_channels: &[DALY_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<DalyBmsCodec>,
    },
    ProtocolDescriptor {
        id: "jikong-bms",
        display_name: "JK / Jikong Smart BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[JIKONG_SERVICE_CHANNEL],
        notify_channels: &[JIKONG_DATA_CHANNEL],
        write_channels: &[JIKONG_DATA_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<JikongBmsCodec>,
    },
    ProtocolDescriptor {
        id: "ant-bms",
        display_name: "ANT Smart BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[ANT_SERVICE_CHANNEL],
        notify_channels: &[ANT_DATA_CHANNEL],
        write_channels: &[ANT_DATA_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<AntBmsCodec>,
    },
    ProtocolDescriptor {
        id: "greenway-bms",
        display_name: "Greenway Smart BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[GREENWAY_SERVICE_CHANNEL],
        notify_channels: &[GREENWAY_DATA_CHANNEL],
        write_channels: &[GREENWAY_DATA_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<GreenwayBmsCodec>,
    },
    ProtocolDescriptor {
        id: "ennoid-vesc-bms",
        display_name: "ENNOID / VESC-BMS Standalone BMS",
        endpoint_role: ProtocolEndpointRole::StandaloneBms,
        inherent_vehicle_kind: None,
        service_channels: &[ENNOID_SERVICE_CHANNEL],
        notify_channels: &[ENNOID_NOTIFY_CHANNEL],
        write_channels: &[ENNOID_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<EnnoidBmsCodec>,
    },
    // --- Electric Unicycles (5) ---
    ProtocolDescriptor {
        id: "kingsong",
        display_name: "KingSong EUC",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::ElectricUnicycle),
        service_channels: &[KINGSONG_SERVICE_CHANNEL],
        notify_channels: &[KINGSONG_DATA_CHANNEL],
        write_channels: &[KINGSONG_DATA_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<KingSongCodec>,
    },
    ProtocolDescriptor {
        id: "inmotion-v2",
        display_name: "InMotion V2 EUC",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::ElectricUnicycle),
        service_channels: &[INMOTION_V2_SERVICE_CHANNEL],
        notify_channels: &[INMOTION_V2_NOTIFY_CHANNEL],
        write_channels: &[INMOTION_V2_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<InMotionV2Codec>,
    },
    ProtocolDescriptor {
        id: "inmotion-v1",
        display_name: "InMotion V1 Legacy EUC",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::ElectricUnicycle),
        service_channels: &[INMOTION_V1_NOTIFY_SERVICE, INMOTION_V1_WRITE_SERVICE],
        notify_channels: &[INMOTION_V1_NOTIFY_CHANNEL],
        write_channels: &[INMOTION_V1_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<InMotionV1Codec>,
    },
    ProtocolDescriptor {
        id: "ninebot-one",
        display_name: "Ninebot One EUC",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::ElectricUnicycle),
        service_channels: &[NINEBOT_ONE_SERVICE_CHANNEL],
        notify_channels: &[NINEBOT_ONE_DATA_CHANNEL],
        write_channels: &[NINEBOT_ONE_DATA_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<NinebotOneCodec>,
    },
    ProtocolDescriptor {
        id: "ninebot-z",
        display_name: "Ninebot One Z EUC",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::ElectricUnicycle),
        service_channels: &[NINEBOT_Z_SERVICE_CHANNEL],
        notify_channels: &[NINEBOT_Z_NOTIFY_CHANNEL],
        write_channels: &[NINEBOT_Z_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<NinebotZCodec>,
    },
    // --- Onewheel & VESC Custom Balance (2) ---
    ProtocolDescriptor {
        id: "vesc-float",
        display_name: "VESC Float Package",
        endpoint_role: ProtocolEndpointRole::Controller,
        inherent_vehicle_kind: None,
        service_channels: &[VESC_FLOAT_SERVICE_CHANNEL],
        notify_channels: &[VESC_FLOAT_NOTIFY_CHANNEL],
        write_channels: &[VESC_FLOAT_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<VescFloatCodec>,
    },
    ProtocolDescriptor {
        id: "onewheel-fm-legacy",
        display_name: "Future Motion Onewheel Legacy GATT",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Onewheel),
        service_channels: &[ONEWHEEL_FM_SERVICE_CHANNEL],
        notify_channels: &[
            ONEWHEEL_FM_HARDWARE_REV_CHANNEL,
            ONEWHEEL_FM_FIRMWARE_REV_CHANNEL,
            ONEWHEEL_FM_BATTERY_REMAINING_CHANNEL,
            ONEWHEEL_FM_BATTERY_VOLTAGE_CHANNEL,
            ONEWHEEL_FM_TEMPERATURES_CHANNEL,
        ],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<OnewheelFmCodec>,
    },
    // --- Electric Scooters (5) ---
    ProtocolDescriptor {
        id: "xiaomi-m365",
        display_name: "Xiaomi M365 Classic Scooter",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Scooter),
        service_channels: &[M365_SERVICE_CHANNEL],
        notify_channels: &[M365_NOTIFY_CHANNEL],
        write_channels: &[M365_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<XiaomiM365Codec>,
    },
    ProtocolDescriptor {
        id: "ninebot-es",
        display_name: "Ninebot ES / Max G30 Classic Scooter",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Scooter),
        service_channels: &[NINEBOT_ES_SERVICE_CHANNEL],
        notify_channels: &[NINEBOT_ES_NOTIFY_CHANNEL],
        write_channels: &[NINEBOT_ES_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<NinebotEsCodec>,
    },
    ProtocolDescriptor {
        id: "zydtech-epf1",
        display_name: "Zydtech / ePowerFun ePF-1 Scooter",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Scooter),
        service_channels: &[ZYDTECH_SERVICE_CHANNEL],
        notify_channels: &[ZYDTECH_NOTIFY_CHANNEL],
        write_channels: &[ZYDTECH_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<ZydtechCodec>,
    },
    ProtocolDescriptor {
        id: "lenzod",
        display_name: "LENZOD Clone Scooter",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Scooter),
        service_channels: &[LENZOD_SERVICE_CHANNEL],
        notify_channels: &[LENZOD_NOTIFY_CHANNEL],
        write_channels: &[LENZOD_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<LenzodCodec>,
    },
    ProtocolDescriptor {
        id: "xbot-v3",
        display_name: "XBOT / LebiTEC Variant 3 Scooter",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Scooter),
        service_channels: &[XBOT_SERVICE_CHANNEL],
        notify_channels: &[XBOT_NOTIFY_CHANNEL],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<XbotCodec>,
    },
    // --- Generic E-Skate Transport & BLE Bridges (2) ---
    ProtocolDescriptor {
        id: "tuya-ble-transport",
        display_name: "Tuya BLE Generic Transport",
        endpoint_role: ProtocolEndpointRole::Controller,
        inherent_vehicle_kind: None,
        service_channels: &[TUYA_FD50_SERVICE_CHANNEL, TUYA_A201_SERVICE_CHANNEL],
        notify_channels: &[TUYA_FD50_NOTIFY_CHANNEL, TUYA_A201_NOTIFY_CHANNEL],
        write_channels: &[TUYA_FD50_WRITE_CHANNEL, TUYA_A201_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<TuyaBleTransportCodec>,
    },
    ProtocolDescriptor {
        id: "robogotchi-bridge",
        display_name: "FreeSK8 / Robogotchi BLE Bridge",
        endpoint_role: ProtocolEndpointRole::Bridge,
        inherent_vehicle_kind: None,
        service_channels: &[ROBOGOTCHI_SERVICE_CHANNEL],
        notify_channels: &[ROBOGOTCHI_LOGGER_NOTIFY_CHANNEL],
        write_channels: &[ROBOGOTCHI_LOGGER_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<RobogotchiCodec>,
    },
    // --- Pedal Ebikes & Standard Cycling Sensors (7) ---
    ProtocolDescriptor {
        id: "ble-cycling-sensors",
        display_name: "Bluetooth SIG Cycling Sensors (CSC/CPS/FTMS/BAS)",
        endpoint_role: ProtocolEndpointRole::CyclingSensor,
        inherent_vehicle_kind: None,
        service_channels: &[
            BLE_CSC_SERVICE_CHANNEL,
            BLE_CPS_SERVICE_CHANNEL,
            BLE_FTMS_SERVICE_CHANNEL,
            BLE_BATTERY_SERVICE_CHANNEL,
        ],
        notify_channels: &[
            BLE_CSC_MEASUREMENT_CHANNEL,
            BLE_CPS_MEASUREMENT_CHANNEL,
            BLE_FTMS_INDOOR_BIKE_CHANNEL,
            BLE_BATTERY_LEVEL_CHANNEL,
        ],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<BleCyclingSensorCodec>,
    },
    ProtocolDescriptor {
        id: "shimano-steps",
        display_name: "Shimano STEPS / EW-EN100 Ebike",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[SHIMANO_STEPS_SERVICE_CHANNEL],
        notify_channels: &[SHIMANO_STEPS_NOTIFY_CHANNEL],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<ShimanoStepsCodec>,
    },
    ProtocolDescriptor {
        id: "tenways-cgo600",
        display_name: "Tenways CGO600 Ebike",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[TENWAYS_SERVICE_CHANNEL],
        notify_channels: &[TENWAYS_NOTIFY_CHANNEL],
        write_channels: &[TENWAYS_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<TenwaysCodec>,
    },
    ProtocolDescriptor {
        id: "mahle-ebikemotion",
        display_name: "Mahle / ebikemotion Ebike",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[],
        notify_channels: &[MAHLE_NOTIFY_CHANNEL],
        write_channels: &[MAHLE_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<MahleCodec>,
    },
    ProtocolDescriptor {
        id: "bosch-ldi",
        display_name: "Bosch Smart System Official LDI",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[BOSCH_LDI_SERVICE_CHANNEL],
        notify_channels: &[BOSCH_LDI_NOTIFY_CHANNEL],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<BoschLdiCodec>,
    },
    ProtocolDescriptor {
        id: "fiido-ebike",
        display_name: "Fiido Adult / Air Ebike",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[FIIDO_ADULT_SERVICE_CHANNEL, FIIDO_AIR_SERVICE_CHANNEL],
        notify_channels: &[FIIDO_ADULT_NOTIFY_CHANNEL, FIIDO_AIR_NOTIFY_CHANNEL],
        write_channels: &[FIIDO_ADULT_WRITE_CHANNEL, FIIDO_AIR_WRITE_CHANNEL],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<FiidoCodec>,
    },
    ProtocolDescriptor {
        id: "cowboy-ebike",
        display_name: "Cowboy Ebike Dashboard",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: Some(VehicleKind::Ebike),
        service_channels: &[COWBOY_SERVICE_CHANNEL],
        notify_channels: &[COWBOY_NOTIFY_CHANNEL],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<CowboyCodec>,
    },
    // --- E-Motos & Aftermarket Controllers (3) ---
    ProtocolDescriptor {
        id: "stark-varg",
        display_name: "Stark VARG E-Moto",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: None,
        service_channels: &[
            STARK_BATTERY_SERVICE,
            STARK_DRIVE_SERVICE,
            STARK_STATUS_SERVICE,
        ],
        notify_channels: &[
            STARK_SOC_CHANNEL,
            STARK_SPEED_RPM_CHANNEL,
            STARK_MAP_CHANNEL,
            STARK_STATUS_CHANNEL,
        ],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<StarkVargCodec>,
    },
    ProtocolDescriptor {
        id: "zero-gen3",
        display_name: "Zero Motorcycles Gen3 BLE",
        endpoint_role: ProtocolEndpointRole::WholeVehicle,
        inherent_vehicle_kind: None,
        service_channels: &[ZERO_GEN3_SERVICE_CHANNEL],
        notify_channels: &[
            ZERO_GEN3_DATA_NOTIFY_CHANNEL,
            ZERO_GEN3_CREDITS_NOTIFY_CHANNEL,
            ZERO_GEN3_MTU_NOTIFY_CHANNEL,
        ],
        write_channels: &[
            ZERO_GEN3_DATA_WRITE_CHANNEL,
            ZERO_GEN3_CREDITS_WRITE_CHANNEL,
            ZERO_GEN3_MTU_WRITE_CHANNEL,
        ],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<ZeroGen3Codec>,
    },
    ProtocolDescriptor {
        id: "fardriver",
        display_name: "FarDriver / Nanjing Controller",
        endpoint_role: ProtocolEndpointRole::Controller,
        inherent_vehicle_kind: None,
        service_channels: &[],
        notify_channels: &[],
        write_channels: &[],
        verification: VerificationStatus::SourceVerified,
        construct_session: build_session::<FarDriverCodec>,
    },
];

/// Looks up a registered protocol descriptor by its stable lowercase `id`.
#[must_use]
pub fn find_protocol_descriptor(id: &str) -> Option<&'static ProtocolDescriptor> {
    PROTOCOL_DESCRIPTORS.iter().find(|desc| desc.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use cutout_core::{
        ControlRefusalReason, DeviceCommand, DeviceEvent, LightState, SessionInput, SessionOutput,
    };

    use super::*;

    #[test]
    fn catalog_integrity_enforces_unique_ids_role_boundaries_and_read_only_refusal() {
        assert_eq!(PROTOCOL_DESCRIPTORS.len(), 30);

        let mut seen_ids = HashSet::new();
        for desc in PROTOCOL_DESCRIPTORS {
            assert_ne!(desc.id.len(), 0);
            assert_ne!(desc.display_name.len(), 0);
            assert!(
                desc.id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "protocol id must be lowercase kebab-case: {}",
                desc.id
            );
            assert!(
                seen_ids.insert(desc.id),
                "duplicate protocol descriptor id: {}",
                desc.id
            );
            assert_eq!(
                desc.verification,
                VerificationStatus::SourceVerified,
                "protocol {} must remain SourceVerified until hardware capture proves otherwise",
                desc.id
            );
            assert!(
                find_protocol_descriptor(desc.id).is_some(),
                "lookup must resolve {}",
                desc.id
            );

            // Standalone BMS, Controllers, Cycling Sensors, and Bridges MUST never infer VehicleKind!
            match desc.endpoint_role {
                ProtocolEndpointRole::StandaloneBms
                | ProtocolEndpointRole::Controller
                | ProtocolEndpointRole::CyclingSensor
                | ProtocolEndpointRole::Bridge => {
                    assert_eq!(
                        desc.inherent_vehicle_kind, None,
                        "non-whole-vehicle role {:?} ({}) must not infer VehicleKind",
                        desc.endpoint_role, desc.id
                    );
                }
                ProtocolEndpointRole::WholeVehicle => {}
            }

            // Every registered session must instantiate cleanly and refuse write/control commands.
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
                "catalog session {} must refuse write/control commands",
                desc.id
            );
        }
        assert!(find_protocol_descriptor("nonexistent-protocol").is_none());
    }
}
