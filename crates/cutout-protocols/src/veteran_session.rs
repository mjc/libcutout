use cutout_core::{
    BATTERY_TEMPERATURE_VALUES_PER_PAGE, BatteryCurrent, BatteryCurrentPolarity, BatteryInfo,
    BatteryPageKind, BatteryPageMetadata, BatteryPagePayload, BatteryReadback, BatterySpec,
    BmsPackCurrents, Capabilities, CommandKind, Count, DeviceEvent, GattChannel, GattFingerprint,
    GattRoles, Measured, ModelRegistryEntry, MonotonicTimestamp, NotificationByteLen,
    NotificationIngestOutcome, ParserError, ParserGapEvidence, PayloadBodyLen, PayloadClassifier,
    Power, ProtocolFamily, ProtocolSelector, Quantity, ReadOnlyResponse, ReportedBatteryCurrent,
    ReservedPayloadEvidence, SemanticEventCount, SeriesCount, SessionOutput, SessionOutputError,
    SessionOutputSink, Temperature, Unit, VerificationStatus, VerifiedValue, Voltage,
};

use crate::{
    AeroProbe, AeroRequestEncoder, Manufacturer, ProtocolModelSpec, ReadOnlyNotificationDecoder,
    RegisteredModelSpec, RequestDisposition, SupportsReadRequests, VETERAN_DATA_CHANNEL,
    VETERAN_SERVICE_CHANNEL, VeteranBmsCellPage, VeteranBmsMetadataPage, VeteranBmsPageEvidence,
    VeteranBmsTemperaturePage, VeteranFrame, VeteranFrameParseResult, VeteranFrameReassembler,
    VeteranReassemblyError, VeteranTelemetry, VeteranTelemetryError, decode_veteran_bms_page,
    session::push_parser_error,
};

/// Veteran/LeaperKim/NOSFET notification decoder for NOSFET Aero telemetry.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VeteranNotificationDecoder {
    pub(crate) reassembler: VeteranFrameReassembler,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CompletedFrame;

impl Unit for CompletedFrame {
    type Dimension = Count;
}

type CompletedFrames = Quantity<Count, CompletedFrame, usize>;

impl ReadOnlyNotificationDecoder for VeteranNotificationDecoder {
    fn reset(&mut self) {
        self.reassembler.reset();
    }

    fn handle_notification(
        &mut self,
        channel: GattChannel,
        bytes: &[u8],
        monotonic_ms: MonotonicTimestamp,
        output: &mut dyn SessionOutputSink,
    ) -> Result<(), SessionOutputError> {
        let mut completed_frames = CompletedFrames::default();
        let mut buffered = false;
        let mut emitted_outcome = false;
        for byte in bytes {
            match self.reassembler.feed_byte_result(*byte) {
                Ok(VeteranFrameParseResult::Complete(frame)) => {
                    completed_frames = completed_frames.next();
                    buffered = false;
                    let event_count = push_veteran_frame(&frame, monotonic_ms, output)?;
                    push_veteran_ingest_outcome_for_frame(
                        &frame,
                        channel,
                        NotificationByteLen::from_bytes(bytes.len()),
                        monotonic_ms,
                        event_count,
                        output,
                    )?;
                    emitted_outcome = true;
                }
                Ok(VeteranFrameParseResult::Buffered) => {
                    buffered = true;
                }
                Ok(VeteranFrameParseResult::Seeking) => {
                    buffered = false;
                }
                Err(VeteranReassemblyError::CrcMismatch) => {
                    push_parser_error(ParserError::BadChecksum, output)?;
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            ProtocolFamily::VeteranLeaperkimNosfet,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            ParserError::BadChecksum,
                        ),
                    ))?;
                    emitted_outcome = true;
                    buffered = false;
                }
                Err(VeteranReassemblyError::OversizedFrame { claimed, max }) => {
                    let error = ParserError::OversizedFrame { claimed, max };
                    push_parser_error(error, output)?;
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            ProtocolFamily::VeteranLeaperkimNosfet,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            error,
                        ),
                    ))?;
                    emitted_outcome = true;
                    buffered = false;
                }
                Err(VeteranReassemblyError::InvalidFrame) => {
                    push_parser_error(ParserError::MalformedFrame, output)?;
                    output.push(SessionOutput::NotificationIngest(
                        NotificationIngestOutcome::parser_diagnostic(
                            ProtocolFamily::VeteranLeaperkimNosfet,
                            channel,
                            NotificationByteLen::from_bytes(bytes.len()),
                            monotonic_ms,
                            ParserError::MalformedFrame,
                        ),
                    ))?;
                    emitted_outcome = true;
                    buffered = false;
                }
            }
        }

        if completed_frames.has_no_events() && !emitted_outcome {
            output.push(SessionOutput::NotificationIngest(if buffered {
                NotificationIngestOutcome::buffered_fragment(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                    channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    monotonic_ms,
                )
            } else {
                NotificationIngestOutcome::ignored(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                    channel,
                    NotificationByteLen::from_bytes(bytes.len()),
                    monotonic_ms,
                )
            }))?;
        }
        Ok(())
    }
}

fn push_veteran_ingest_outcome_for_frame(
    frame: &VeteranFrame,
    channel: GattChannel,
    notification_len: NotificationByteLen,
    monotonic_ms: MonotonicTimestamp,
    event_count: SemanticEventCount,
    output: &mut dyn SessionOutputSink,
) -> Result<(), SessionOutputError> {
    if let Some(evidence) = VeteranBmsPageEvidence::from_frame(frame)
        && evidence.kind == BatteryPageKind::Raw
    {
        if evidence.selector == ProtocolSelector::new(8) {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::known_reserved(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                    channel,
                    notification_len,
                    monotonic_ms,
                    ReservedPayloadEvidence {
                        classifier: PayloadClassifier::selector(evidence.selector),
                        body_len: PayloadBodyLen::from_bytes(evidence.body.len()),
                        verification: VerificationStatus::HardwareVerified,
                    },
                ),
            ))?;
        } else {
            output.push(SessionOutput::NotificationIngest(
                NotificationIngestOutcome::parser_gap(
                    ProtocolFamily::VeteranLeaperkimNosfet,
                    channel,
                    notification_len,
                    monotonic_ms,
                    ParserGapEvidence {
                        classifier: PayloadClassifier::selector(evidence.selector),
                        body_len: PayloadBodyLen::from_bytes(evidence.body.len()),
                    },
                ),
            ))?;
        }
        return Ok(());
    }

    output.push(SessionOutput::NotificationIngest(
        NotificationIngestOutcome::semantic_events(
            ProtocolFamily::VeteranLeaperkimNosfet,
            channel,
            notification_len,
            monotonic_ms,
            event_count,
        ),
    ))
}

fn push_veteran_frame(
    frame: &VeteranFrame,
    monotonic_ms: MonotonicTimestamp,
    output: &mut dyn SessionOutputSink,
) -> Result<SemanticEventCount, SessionOutputError> {
    match VeteranTelemetry::decode(frame) {
        Ok(telemetry) => {
            let settings_responses = telemetry.to_settings_responses();
            let settings_count = SemanticEventCount::from_events(settings_responses.len());
            let mut delta = telemetry.to_delta(monotonic_ms);
            let bms_evidence = VeteranBmsPageEvidence::from_frame(frame);
            if let Some(evidence) = bms_evidence {
                let metadata_current = if evidence.kind == BatteryPageKind::Metadata {
                    VeteranBmsMetadataPage::from_body(evidence.selector, evidence.body)
                        .ok()
                        .map(veteran_bms_combined_pack_current)
                } else {
                    None
                };
                if let Some(combined_pack_current) = metadata_current {
                    delta.battery_current = Some(Measured::reported(combined_pack_current));
                    delta.power =
                        Power::from_pack_voltage_current(telemetry.voltage, combined_pack_current)
                            .map(Measured::calculated);
                    if delta.power.is_some() {
                        delta.power_domain = cutout_core::PowerMeasurementDomain::BatteryPack;
                    }
                } else {
                    delta.battery_current = None;
                    delta.power = None;
                }
            }
            output.push(SessionOutput::Event(DeviceEvent::Telemetry(delta)))?;
            output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                telemetry.to_firmware_response(),
            )))?;
            for response in settings_responses {
                output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                    response,
                )))?;
            }
            if let Some(evidence) = bms_evidence {
                if evidence.kind != BatteryPageKind::Raw
                    && let Some(readback) = veteran_bms_readback(evidence)
                {
                    output.push(SessionOutput::Event(DeviceEvent::read_only_response(
                        ReadOnlyResponse::Battery(readback),
                    )))?;
                    return Ok(SemanticEventCount::from_events(3).saturating_add(settings_count));
                }
            }
            Ok(SemanticEventCount::from_events(2).saturating_add(settings_count))
        }
        Err(VeteranTelemetryError::FrameTooShort) => {
            push_parser_error(ParserError::MalformedFrame, output)?;
            Ok(SemanticEventCount::from_events(2))
        }
    }
}

fn veteran_bms_readback(evidence: VeteranBmsPageEvidence<'_>) -> Option<BatteryReadback> {
    if evidence.kind == BatteryPageKind::Temperature {
        return VeteranBmsTemperaturePage::from_body(evidence.selector, evidence.body)
            .ok()
            .map(veteran_bms_temperature_payload)
            .map(BatteryReadback::available);
    }
    if evidence.kind == BatteryPageKind::Metadata {
        return VeteranBmsMetadataPage::from_body(evidence.selector, evidence.body)
            .ok()
            .map(veteran_bms_metadata_payload)
            .map(BatteryReadback::available);
    }

    let observed_cell_values = VeteranBmsCellPage::from_body(evidence.selector, evidence.body)
        .map_or(0, |page| {
            u8::try_from(page.cell_voltage.len()).unwrap_or_default()
        });
    decode_veteran_bms_page(
        evidence.selector,
        observed_cell_values,
        BatteryInfo::default(),
        VerificationStatus::HardwareVerified,
    )
    .ok()
}

fn veteran_bms_temperature_payload(page: VeteranBmsTemperaturePage) -> BatteryPagePayload {
    let first_temperature = page
        .temperatures
        .first()
        .copied()
        .unwrap_or(Temperature::from_millicelsius(0));
    let mut temperatures = [None; BATTERY_TEMPERATURE_VALUES_PER_PAGE];
    for (slot, temperature) in temperatures.iter_mut().zip(page.temperatures) {
        *slot = Some(Measured::reported(temperature));
    }
    let battery = BatteryInfo {
        temperature: Some(Measured::reported(first_temperature)),
        ..BatteryInfo::default()
    };
    BatteryPagePayload::temperature_values(
        BatteryPageMetadata::temperature(page.selector, VerificationStatus::HardwareVerified),
        battery,
        temperatures,
    )
}

fn veteran_bms_combined_pack_current(page: VeteranBmsMetadataPage) -> BatteryCurrent {
    let total_milliamps = page.currents[0]
        .as_milliamps()
        .saturating_add(page.currents[1].as_milliamps());
    ReportedBatteryCurrent::from_milliamps(total_milliamps)
        .normalize(BatteryCurrentPolarity::PositiveIsOut)
}

pub(crate) fn veteran_bms_metadata_payload(page: VeteranBmsMetadataPage) -> BatteryPagePayload {
    let current_0 = page.currents[0].normalize(BatteryCurrentPolarity::PositiveIsOut);
    let current_1 = page.currents[1].normalize(BatteryCurrentPolarity::PositiveIsOut);
    let battery = BatteryInfo {
        current: Some(Measured::reported(current_0)),
        ..BatteryInfo::default()
    };
    BatteryPagePayload::raw(
        BatteryPageMetadata::metadata(page.selector, VerificationStatus::HardwareVerified),
        battery,
    )
    .with_bms_pack_currents(BmsPackCurrents::reported(current_0, current_1))
}

/// NOSFET Aero read-only model spec.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NosfetAeroModel;

const NOSFET_AERO_MODEL_GATT: [GattFingerprint; 1] = [GattFingerprint {
    service: VETERAN_SERVICE_CHANNEL,
    characteristic: VETERAN_DATA_CHANNEL,
    roles: GattRoles::empty()
        .with_read()
        .with_write()
        .with_write_without_response()
        .with_notify(),
    verification: VerificationStatus::HardwareVerified,
}];

impl ProtocolModelSpec for NosfetAeroModel {
    const MANUFACTURER: Manufacturer = Manufacturer::Nosfet;
    const MODEL: &'static str = "NOSFET Aero";
    const PROTOCOL: ProtocolFamily = ProtocolFamily::VeteranLeaperkimNosfet;
}

impl RegisteredModelSpec for NosfetAeroModel {
    const REGISTRY_ENTRY: ModelRegistryEntry = ModelRegistryEntry {
        manufacturer: cutout_core::ManufacturerKey::new("NOSFET"),
        model: cutout_core::ModelKey::new(Self::MODEL),
        protocol_family: Self::PROTOCOL,
        advertised_name_hints: &["NF2557", "Aero", "NOSFET"],
        wire_model_id: Some(VerifiedValue {
            value: 43,
            verification: VerificationStatus::HardwareVerified,
        }),
        battery: Some(BatterySpec {
            series_cells: SeriesCount::new(30),
            nominal_capacity: None,
            voltage_range: Voltage::from_millivolts(91_000)..=Voltage::from_millivolts(126_000),
            verification: VerificationStatus::HardwareVerified,
        }),
        bms: None,
        gatt: &NOSFET_AERO_MODEL_GATT,
        capabilities: <Self as SupportsReadRequests>::READ_CAPABILITIES,
        verification: VerificationStatus::HardwareVerified,
    };
}

impl SupportsReadRequests for NosfetAeroModel {
    type Probe = AeroProbe;

    const READ_CAPABILITIES: Capabilities = Capabilities::from_supported_commands([
        CommandKind::RequestIdentity,
        CommandKind::RequestFirmwareInfo,
        CommandKind::RequestTelemetry,
        CommandKind::RequestBatteryInfo,
        CommandKind::RequestDiagnostics,
    ]);
    const WRITE_CHANNEL: GattChannel = VETERAN_DATA_CHANNEL;
    const SUBSCRIBE_CHANNEL: GattChannel = VETERAN_DATA_CHANNEL;
    type NotificationDecoder = VeteranNotificationDecoder;

    fn encode_read_command(kind: CommandKind) -> Option<RequestDisposition<Self::Probe>> {
        AeroRequestEncoder::encode_command(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(value: u64) -> MonotonicTimestamp {
        MonotonicTimestamp::new(value)
    }

    #[test]
    fn veteran_accepted_channel_ignored_outcome_preserves_family() {
        let channel = GattChannel::from_bytes([0x66; 16]);
        let mut decoder = VeteranNotificationDecoder::default();
        let mut outputs = Vec::new();

        decoder
            .handle_notification(channel, &[0xff], ms(7), &mut outputs)
            .expect("vec output sink cannot fill");

        assert_eq!(
            outputs.as_slice(),
            &[SessionOutput::NotificationIngest(
                NotificationIngestOutcome::Ignored(cutout_core::NotificationEvidence::new(
                    Some(ProtocolFamily::VeteranLeaperkimNosfet),
                    channel,
                    NotificationByteLen::from_bytes(1),
                    ms(7),
                ))
            )]
        );
    }
}
