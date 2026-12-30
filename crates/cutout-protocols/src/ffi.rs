use cutout_core::{
    ControlRefusal, HostSession, MonotonicTimestamp, OwnedSessionInput, ParserDiagnostics,
    ProtocolSession, RideOperatingState, SessionInput, SessionOutput, TelemetrySnapshot,
};

use crate::{
    BegodeFalconModel, NosfetAeroModel, ReadOnlySession, StationarySettingsWriteSession,
    SupportsBenignControls, SupportsSettingsWrites, VescBoardProfile, VescGenericModel,
    VescNotificationDecoder,
};

type AeroBenignControlHost = HostSession<StationarySettingsWriteSession<NosfetAeroModel>>;
type FalconBenignControlHost = HostSession<StationarySettingsWriteSession<BegodeFalconModel>>;
type VescReadOnlyHost = HostSession<ReadOnlySession<VescGenericModel>>;

fn output_is_telemetry(output: &cutout_core::SessionOutput) -> bool {
    match output {
        cutout_core::SessionOutput::Event(cutout_core::DeviceEvent::Telemetry(_)) => true,
        _ => false,
    }
}

/// Owned result of one concrete mobile session step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConcreteSessionStepResultDto {
    /// Owned outputs emitted by the wrapped session.
    pub outputs: Vec<SessionOutput>,

    /// Stable error value surfaced from outputs or construction checks.
    pub error: Option<ConcreteSessionErrorDto>,

    /// Retained BMS observations after applying this step.
    pub bms_observation_summary: cutout_core::BmsObservationSummary,

    /// Retained BMS temperatures after applying this step.
    pub bms_temperature_summary: cutout_core::BmsTemperatureSummary,

    /// Retained BMS currents after applying this step.
    pub bms_current_summary: cutout_core::BmsCurrentSummary,
}

impl From<crate::DeviceSessionStep> for ConcreteSessionStepResultDto {
    fn from(value: crate::DeviceSessionStep) -> Self {
        let crate::DeviceSessionStep {
            outputs,
            error,
            bms_observation_summary,
            bms_temperature_summary,
            bms_current_summary,
        } = value;
        Self {
            outputs,
            error: error.map(|refusal| ConcreteSessionErrorDto::CommandRefused { refusal }),
            bms_observation_summary,
            bms_temperature_summary,
            bms_current_summary,
        }
    }
}

/// Stable concrete mobile-wrapper error DTO.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConcreteSessionErrorDto {
    /// A command was refused by the read-only protocol shell.
    CommandRefused {
        /// Refusal details from the core domain model.
        refusal: ControlRefusal,
    },

    /// The requested Falcon construction profile is not supported yet.
    UnsupportedFalconProfile {
        /// Unsupported Falcon construction profile.
        profile: ConcreteFalconProfileDto,
    },
}

/// Concrete Falcon construction profile for mobile bindings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConcreteFalconProfileDto {
    /// Default known Falcon profile.
    Default,

    /// Deliberate unsupported sentinel used to keep binding errors typed.
    Unsupported,
}

macro_rules! impl_host_session_methods {
    ($ty:ident) => {
        impl $ty {
            pub(crate) fn next_tick_at(&self) -> Option<MonotonicTimestamp> {
                self.host.protocol_session().next_tick_at()
            }

            /// Drives one owned input and returns owned outputs plus any stable error DTO.
            #[must_use]
            pub fn ingest_checked(
                &mut self,
                input: &OwnedSessionInput,
            ) -> ConcreteSessionStepResultDto {
                self.ingest_typed(input).into()
            }

            /// Drains owned outputs accumulated since the previous drain.
            #[must_use]
            pub fn drain_outputs(&mut self) -> Vec<SessionOutput> {
                self.host.drain_outputs()
            }

            /// Returns the latest telemetry snapshot.
            #[must_use]
            pub fn current_snapshot(&self) -> TelemetrySnapshot {
                self.host.current_snapshot()
            }

            /// Returns accumulated parser diagnostics.
            #[must_use]
            pub fn diagnostics(&self) -> ParserDiagnostics {
                self.host.diagnostics()
            }
        }

        impl Default for $ty {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

macro_rules! impl_benign_control_session {
    ($ty:ident, $model:ty) => {
        impl_host_session_methods!($ty);

        impl $ty {
            pub(crate) fn setting_authorization_expires_at(
                &self,
                authorization: crate::session::SettingWriteAuthorization,
            ) -> MonotonicTimestamp {
                self.host
                    .protocol_session()
                    .setting_authorization_expires_at(authorization)
            }

            pub(crate) fn bind_setting_operation(
                &mut self,
                id: cutout_core::TransportOperationId,
            ) -> (Option<crate::session::SettingWriteAuthorization>, usize) {
                self.host.session_mut().bind_setting_operation(id)
            }

            pub(crate) fn setting_write_is_current(
                &self,
                authorization: crate::session::SettingWriteAuthorization,
                at: MonotonicTimestamp,
            ) -> bool {
                self.host
                    .protocol_session()
                    .setting_write_is_current(authorization, at)
            }

            /// Creates a telemetry session wrapper with allow-listed headlight control.
            #[must_use]
            pub fn new() -> Self {
                Self {
                    host: HostSession::new(StationarySettingsWriteSession::<$model>::default()),
                    last_telemetry_ms: None,
                }
            }

            /// Arms stationary settings writes from current, explicitly classified ride state.
            pub fn arm_settings_writes(
                &mut self,
                state: RideOperatingState,
                speed_mm_per_second: Option<i32>,
                monotonic_ms: u64,
            ) -> bool {
                if (match state {
                    RideOperatingState::Standing | RideOperatingState::Riding => true,
                    _ => false,
                }) && self
                    .last_telemetry_ms
                    .is_some_and(|observed| monotonic_ms.saturating_sub(observed) > 5_000)
                {
                    return false;
                }
                arm_stationary_settings::<$model>(
                    &mut self.host,
                    state,
                    speed_mm_per_second,
                    monotonic_ms,
                )
            }

            /// Drives one owned input through the wrapped protocol reactor.
            pub fn ingest(&mut self, input: &OwnedSessionInput) {
                ingest_timestamped_command(&mut self.host, input);
            }

            /// Sets the host timestamp before a command input that carries no core timestamp.
            pub fn set_monotonic(&mut self, monotonic_ms: u64) {
                self.host
                    .session_mut()
                    .set_monotonic(MonotonicTimestamp::new(monotonic_ms));
            }

            /// Drains original domain outputs before conversion for shared state owners.
            pub(crate) fn ingest_typed(
                &mut self,
                input: &OwnedSessionInput,
            ) -> crate::DeviceSessionStep {
                self.ingest(input);
                let result = crate::DeviceSessionStep::drain(
                    &mut self.host,
                    input,
                    StationarySettingsWriteSession::<$model>::capabilities(),
                );
                if match input {
                    OwnedSessionInput::LinkUp { .. } | OwnedSessionInput::LinkDown => true,
                    _ => false,
                } {
                    self.last_telemetry_ms = None;
                }
                if let OwnedSessionInput::Notification { monotonic_ms, .. } = input
                    && result.outputs.iter().any(output_is_telemetry)
                {
                    self.last_telemetry_ms = Some(monotonic_ms.get());
                }
                result
            }
        }
    };
}

/// Concrete NOSFET Aero telemetry wrapper with allow-listed headlight control.
#[derive(Clone, Debug)]
pub struct ConcreteAeroBenignControlSession {
    host: AeroBenignControlHost,
    last_telemetry_ms: Option<u64>,
}

impl_benign_control_session!(ConcreteAeroBenignControlSession, NosfetAeroModel);

impl ConcreteAeroBenignControlSession {
    pub(crate) fn notification_buffer_state(&self) -> crate::NotificationBufferState {
        self.host.protocol_session().notification_buffer_state()
    }

    /// Latest validated raw pages for this connection, without replaying observations.
    #[must_use]
    pub fn raw_settings_pages(&self) -> &[crate::RawSettingsPage] {
        self.host.protocol_session().raw_settings_pages()
    }
}

/// Concrete Begode Falcon telemetry wrapper with allow-listed headlight control.
#[derive(Clone, Debug)]
pub struct ConcreteFalconBenignControlSession {
    host: FalconBenignControlHost,
    last_telemetry_ms: Option<u64>,
}

impl_benign_control_session!(ConcreteFalconBenignControlSession, BegodeFalconModel);

impl ConcreteFalconBenignControlSession {
    /// Creates a telemetry and headlight-control session for a selected Falcon profile.
    ///
    /// # Errors
    ///
    /// Returns [`ConcreteSessionErrorDto::UnsupportedFalconProfile`] when the
    /// selected profile is not supported by the concrete wrapper.
    pub fn try_new(profile: ConcreteFalconProfileDto) -> Result<Self, ConcreteSessionErrorDto> {
        match profile {
            ConcreteFalconProfileDto::Default => Ok(Self::new()),
            ConcreteFalconProfileDto::Unsupported => {
                Err(ConcreteSessionErrorDto::UnsupportedFalconProfile { profile })
            }
        }
    }
}

/// Concrete mobile-binding read-only session wrapper for generic VESC telemetry.
#[derive(Debug)]
pub struct VescReadOnlySession {
    host: VescReadOnlyHost,
}

impl_host_session_methods!(VescReadOnlySession);

impl VescReadOnlySession {
    pub(crate) fn current_step(&self) -> crate::DeviceSessionStep {
        let telemetry = self.host.session_state().telemetry();
        crate::DeviceSessionStep {
            outputs: Vec::new(),
            error: None,
            bms_observation_summary: telemetry.bms.observation_summary(),
            bms_temperature_summary: telemetry.bms.temperature_summary(),
            bms_current_summary: telemetry.bms.current_summary(),
        }
    }

    pub(crate) fn application_query_state(&self) -> crate::VescApplicationQueryState {
        self.host.protocol_session().application_query_state()
    }
    pub(crate) fn application_query_deadline(&self) -> Option<MonotonicTimestamp> {
        self.host.protocol_session().application_query_deadline()
    }
    pub(crate) fn advance_application_query_deadlines(&mut self, at: MonotonicTimestamp) {
        let local_speed_basis = self.host.protocol_session().user_drivetrain_is_active();
        self.host
            .protocol_session_mut()
            .advance_application_query_deadlines(at);
        self.invalidate_changed_speed_basis(local_speed_basis);
    }
    pub(crate) fn application_query_is_current(
        &self,
        id: cutout_core::ApplicationQueryId,
        at: MonotonicTimestamp,
    ) -> bool {
        self.host
            .protocol_session()
            .application_query_is_current(id, at)
    }
    pub(crate) fn record_application_query_transport(
        &mut self,
        id: cutout_core::ApplicationQueryId,
        index: u16,
        count: u16,
        status: cutout_core::ApplicationQueryTransportStatus,
        at: MonotonicTimestamp,
    ) -> bool {
        self.host
            .protocol_session_mut()
            .record_application_query_transport(id, index, count, status, at)
    }

    pub(crate) fn configure_user_drivetrain(&mut self, value: cutout_core::VescDrivetrain) {
        self.host
            .protocol_session_mut()
            .configure_user_drivetrain(value);
        self.host.invalidate_calculated_speed();
    }
    pub(crate) fn application_discovery(&self) -> crate::VescApplicationDiscovery {
        self.host.protocol_session().application_discovery()
    }

    pub(crate) fn motor_configuration(&self) -> Option<crate::VescMotorConfiguration> {
        self.host.protocol_session().motor_configuration()
    }

    pub(crate) fn set_motor_config_polling_paused(&mut self, paused: bool) {
        self.host
            .protocol_session_mut()
            .set_motor_config_polling_paused(paused);
    }

    pub(crate) fn motor_config_polling_paused(&self) -> bool {
        self.host.protocol_session().motor_config_polling_paused()
    }

    pub(crate) fn settings_evidence(&self) -> crate::vesc_settings_session::VescSettingsEvidence {
        self.host.protocol_session().settings_evidence()
    }

    /// Creates a read-only session wrapper.
    #[must_use]
    pub fn new() -> Self {
        Self {
            host: HostSession::new(ReadOnlySession::<VescGenericModel>::default()),
        }
    }

    /// Creates a read-only session wrapper with known VESC board facts.
    #[must_use]
    pub fn with_board_profile(board_profile: VescBoardProfile) -> Self {
        Self {
            host: HostSession::new(ReadOnlySession::<VescGenericModel>::with_decoder(
                VescNotificationDecoder::with_board_profile(board_profile),
            )),
        }
    }

    /// Drives one owned input through the wrapped protocol reactor.
    pub fn ingest(&mut self, input: &OwnedSessionInput) {
        let local_speed_basis = self.host.protocol_session().user_drivetrain_is_active();
        ingest_timestamped_command(&mut self.host, input);
        self.invalidate_changed_speed_basis(local_speed_basis);
    }

    fn invalidate_changed_speed_basis(&mut self, was_local: bool) {
        if was_local != self.host.protocol_session().user_drivetrain_is_active() {
            self.host.invalidate_calculated_speed();
        }
    }

    /// Drains original domain outputs before conversion for shared state owners.
    pub(crate) fn ingest_typed(&mut self, input: &OwnedSessionInput) -> crate::DeviceSessionStep {
        self.ingest(input);
        crate::DeviceSessionStep::drain(
            &mut self.host,
            input,
            ReadOnlySession::<VescGenericModel>::capabilities(),
        )
    }
}

fn arm_stationary_settings<
    M: crate::ReadOnlyModelSpec + SupportsSettingsWrites + SupportsBenignControls,
>(
    host: &mut HostSession<StationarySettingsWriteSession<M>>,
    state: RideOperatingState,
    speed_mm_per_second: Option<i32>,
    monotonic_ms: u64,
) -> bool {
    let now = MonotonicTimestamp::new(monotonic_ms);
    let snapshot = host.current_snapshot();
    let speed = host.session_mut().fresh_settings_speed(now);
    let charging = host.session_mut().fresh_settings_charging(now);
    if speed.is_none() && !charging {
        host.session_mut().clear_arm();
        return false;
    }
    let maximum =
        M::MAX_SETTINGS_SPEED.map_or(0, |speed| speed.as_millimetres_per_second().unsigned_abs());
    if !charging
        && (snapshot
            .charge_mode
            .is_some_and(|mode| mode.value.is_active())
            || snapshot.operating_state == Some(RideOperatingState::Charging))
        || speed_mm_per_second.is_some_and(|reported| {
            reported.unsigned_abs() > maximum
                || speed.is_some_and(|speed| reported != speed.as_millimetres_per_second())
        })
    {
        host.session_mut().clear_arm();
        return false;
    }
    let Some(arm) = M::arm_settings_write(state, speed, now) else {
        // Failed rearming also cancels work authorized by older ride evidence.
        host.session_mut().clear_arm();
        return false;
    };
    host.session_mut().arm(arm);
    true
}

fn ingest_timestamped_command<S>(host: &mut HostSession<S>, input: &OwnedSessionInput)
where
    S: cutout_core::ProtocolSession,
{
    if let OwnedSessionInput::CommandAt { monotonic_ms, .. } = input {
        host.ingest(SessionInput::Tick {
            monotonic_ms: *monotonic_ms,
        });
    }
    host.ingest(input.as_session_input());
}

#[cfg(test)]
mod tests {
    use cutout_core::{
        Capabilities, CommandKind, ControlRefusal, ControlRefusalReason, DeviceCommand,
        DeviceEvent, LinkInfo, MonotonicTimestamp, OwnedSessionInput, ParserDiagnosticCount,
        RideOperatingState, SafetyClass, SessionOutput, TransportAction, TransportWriteLimit,
    };

    use crate::{BEGODE_DATA_CHANNEL, VESC_NOTIFY_CHANNEL, VETERAN_DATA_CHANNEL};

    use super::{
        ConcreteAeroBenignControlSession, ConcreteFalconBenignControlSession,
        ConcreteFalconProfileDto, ConcreteSessionErrorDto, VescReadOnlySession,
    };

    const fn ms(value: u64) -> MonotonicTimestamp {
        MonotonicTimestamp::new(value)
    }

    #[test]
    fn aero_pack_currents_survive_cell_and_temperature_pages_in_both_mobile_paths() {
        let metadata = hex_literal::hex!(
            "dc5a5c492a6a000000000000ab41001700000d1b
             007d00000226021ca8f607801b0a000080c80000
             808080808080000003f8ffffffffff3211ffae09
             760dfe0195000000000002000242d923fb"
        );
        let cells = hex_literal::hex!(
            "dc5a5c532a7c000000000000ab41001700000cff
             000000000226021ca8f607801afa000080c80000
             808080808080022880803080800e310e310e2f0e
             2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e
             310e2e9e05e3ad"
        );
        let temperatures = hex_literal::hex!(
            "dc5a5c5f2a09000000170000ab6c001700000bea
             045c00000226021ca8f607801b1f000080c80000
             808080808080030689065706a20686067c06f700
             00000000000000000000000e0e0e0200000000a5
             11000053f401c50000000000bffffaf33f9782"
        );
        let mut zero_current = metadata;
        zero_current[69..73].fill(0);
        let declared_len = usize::from(zero_current[3]);
        let crc = crc32fast::hash(&zero_current[..declared_len]);
        zero_current[declared_len..declared_len + 4].copy_from_slice(&crc.to_be_bytes());

        for (index, (frame, selector, expected_current)) in [
            (
                &metadata[..],
                0,
                cutout_core::BatteryCurrent::current_out(20),
            ),
            (&cells[..], 2, cutout_core::BatteryCurrent::current_out(20)),
            (
                &temperatures[..],
                3,
                cutout_core::BatteryCurrent::current_out(20),
            ),
            (&zero_current[..], 0, cutout_core::BatteryCurrent::Zero),
            (&cells[..], 2, cutout_core::BatteryCurrent::Zero),
        ]
        .into_iter()
        .enumerate()
        {
            let mut session = ConcreteAeroBenignControlSession::new();
            session.ingest(&OwnedSessionInput::LinkUp {
                monotonic_ms: ms(1),
                max_write_len: Some(write_len_dto(185)),
            });
            let _ = session.drain_outputs();
            let input = OwnedSessionInput::Notification {
                service: None,
                channel: VETERAN_DATA_CHANNEL,
                bytes: frame.to_vec(),
                monotonic_ms: ms(2 + u64::try_from(index).unwrap()),
            };
            let result = super::ConcreteSessionStepResultDto::from(session.ingest_typed(&input));
            let readback = result
                .outputs
                .into_iter()
                .find_map(|output| match output {
                    SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                        cutout_core::ReadOnlyResponse::Battery(readback),
                    )) => Some(readback),
                    _ => None,
                })
                .expect("captured frame produces a BMS page");
            assert_eq!(
                readback.page().expect("page").page().selector.get(),
                selector
            );
            if index == 0 || index == 3 {
                assert_eq!(
                    result
                        .bms_current_summary
                        .pack_currents
                        .map(cutout_core::BmsPackCurrents::current_0),
                    Some(expected_current),
                    "first current disappeared on selector {selector}"
                );
                assert_eq!(
                    result
                        .bms_current_summary
                        .pack_currents
                        .map(cutout_core::BmsPackCurrents::current_1),
                    Some(expected_current),
                    "second current disappeared on selector {selector}"
                );
            }
        }
    }

    #[test]
    fn drained_bms_pages_carry_the_retained_core_summary() {
        struct Pages;
        impl cutout_core::ProtocolSession for Pages {
            fn handle(
                &mut self,
                input: cutout_core::SessionInput<'_>,
                output: &mut Vec<cutout_core::SessionOutput>,
            ) {
                let cutout_core::SessionInput::Tick { monotonic_ms } = input else {
                    return;
                };
                let (selector, voltage) = if monotonic_ms.get() == 1 {
                    (6, 4_200)
                } else {
                    (2, 4_180)
                };
                let readback = crate::decode_veteran_bms_page(
                    cutout_core::ProtocolSelector::new(selector),
                    (0..15)
                        .map(|_| cutout_core::Voltage::from_millivolts(voltage))
                        .collect(),
                    cutout_core::BatteryInfo::default(),
                    cutout_core::VerificationStatus::Unverified,
                )
                .expect("typed cell page");
                output.push(cutout_core::SessionOutput::Event(
                    cutout_core::DeviceEvent::read_only_response(
                        cutout_core::ReadOnlyResponse::Battery(readback),
                    ),
                ));
            }
        }
        let mut host = cutout_core::HostSession::new(Pages);
        host.tick(MonotonicTimestamp::new(1));
        let first_outputs = host.drain_outputs();
        host.tick(MonotonicTimestamp::new(2));
        let outputs = host.drain_outputs();
        let summary = host.session_state().telemetry().bms.observation_summary();
        let SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
            cutout_core::ReadOnlyResponse::Battery(first_readback),
        )) = &first_outputs[0]
        else {
            panic!("first battery readback")
        };
        assert_eq!(first_readback.observation_event_sequence(), Some(0));
        let SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
            cutout_core::ReadOnlyResponse::Battery(readback),
        )) = &outputs[0]
        else {
            panic!("battery readback")
        };
        assert_eq!(readback.observation_event_sequence(), Some(1));
        assert_eq!(readback.observed_at(), Some(MonotonicTimestamp::new(2)));
        let Some(cutout_core::BatteryPagePayload::CellVoltage(page)) = readback.page() else {
            panic!("cell voltage page");
        };
        assert_eq!(page.cell_voltages.len(), 15);
        assert_eq!(summary.observed_count, 30);
        assert_eq!(
            summary.lowest_index,
            Some(cutout_core::BmsObservationIndex::new(15))
        );
        assert_eq!(
            summary.highest_index,
            Some(cutout_core::BmsObservationIndex::new(45))
        );
        assert_eq!(
            summary
                .voltage_spread
                .map(cutout_core::VoltageDelta::as_millivolts),
            Some(20)
        );
    }

    #[test]
    fn mobile_step_bms_pages_carry_the_retained_core_summary() {
        struct Pages;
        impl cutout_core::ProtocolSession for Pages {
            fn handle(
                &mut self,
                input: cutout_core::SessionInput<'_>,
                output: &mut Vec<cutout_core::SessionOutput>,
            ) {
                let cutout_core::SessionInput::Tick { monotonic_ms } = input else {
                    return;
                };
                let (selector, voltage) = if monotonic_ms.get() == 1 {
                    (6, 4_200)
                } else {
                    (2, 4_180)
                };
                let readback = crate::decode_veteran_bms_page(
                    cutout_core::ProtocolSelector::new(selector),
                    (0..15)
                        .map(|_| cutout_core::Voltage::from_millivolts(voltage))
                        .collect(),
                    cutout_core::BatteryInfo::default(),
                    cutout_core::VerificationStatus::Unverified,
                )
                .expect("typed cell page");
                output.push(cutout_core::SessionOutput::Event(
                    cutout_core::DeviceEvent::read_only_response(
                        cutout_core::ReadOnlyResponse::Battery(readback),
                    ),
                ));
            }
        }

        let mut host = cutout_core::HostSession::new(Pages);
        host.tick(MonotonicTimestamp::new(1));
        let _ = crate::DeviceSessionStep::drain(
            &mut host,
            &OwnedSessionInput::Tick {
                monotonic_ms: ms(1),
            },
            Capabilities::default(),
        );
        host.tick(MonotonicTimestamp::new(2));
        let step = crate::DeviceSessionStep::drain(
            &mut host,
            &OwnedSessionInput::Tick {
                monotonic_ms: ms(2),
            },
            Capabilities::default(),
        );
        let result = super::ConcreteSessionStepResultDto::from(step);
        assert_eq!(result.bms_observation_summary.observed_count, 30);
    }

    #[test]
    fn drained_bms_pages_keep_history_when_the_source_page_cycles() {
        struct CyclingPages;
        impl cutout_core::ProtocolSession for CyclingPages {
            fn handle(
                &mut self,
                input: cutout_core::SessionInput<'_>,
                output: &mut Vec<cutout_core::SessionOutput>,
            ) {
                let cutout_core::SessionInput::Tick { monotonic_ms } = input else {
                    return;
                };
                let (selector, voltage) = match monotonic_ms.get() {
                    1 => (6, 4_200),
                    2 => (2, 4_180),
                    _ => (6, 4_210),
                };
                let readback = crate::decode_veteran_bms_page(
                    cutout_core::ProtocolSelector::new(selector),
                    (0..15)
                        .map(|_| cutout_core::Voltage::from_millivolts(voltage))
                        .collect(),
                    cutout_core::BatteryInfo::default(),
                    cutout_core::VerificationStatus::Unverified,
                )
                .expect("typed cell page");
                output.push(cutout_core::SessionOutput::Event(
                    cutout_core::DeviceEvent::read_only_response(
                        cutout_core::ReadOnlyResponse::Battery(readback),
                    ),
                ));
            }
        }

        let mut host = cutout_core::HostSession::new(CyclingPages);
        for monotonic_ms in 1..=2 {
            host.tick(MonotonicTimestamp::new(monotonic_ms));
            let _ = host.drain_outputs();
        }
        host.tick(MonotonicTimestamp::new(3));
        let _ = host.drain_outputs();
        let summary = host.session_state().telemetry().bms.observation_summary();
        let history = summary
            .observations
            .iter()
            .find(|observation| observation.samples.len() == 2)
            .expect("retained sample history");

        assert_eq!(
            history
                .samples
                .iter()
                .map(|sample| sample.voltage.as_millivolts())
                .collect::<Vec<_>>(),
            vec![4_200, 4_210]
        );
    }

    #[test]
    fn drained_bms_pages_keep_same_timestamp_events_distinct_from_their_shared_summary() {
        struct TwoPages;
        impl cutout_core::ProtocolSession for TwoPages {
            fn handle(
                &mut self,
                input: cutout_core::SessionInput<'_>,
                output: &mut Vec<cutout_core::SessionOutput>,
            ) {
                let cutout_core::SessionInput::Tick { .. } = input else {
                    return;
                };
                for selector in [1, 2] {
                    let readback = crate::decode_veteran_bms_page(
                        cutout_core::ProtocolSelector::new(selector),
                        (0..15)
                            .map(|_| cutout_core::Voltage::from_millivolts(4_209))
                            .collect(),
                        cutout_core::BatteryInfo::default(),
                        cutout_core::VerificationStatus::Unverified,
                    )
                    .expect("typed cell page");
                    output.push(cutout_core::SessionOutput::Event(
                        cutout_core::DeviceEvent::read_only_response(
                            cutout_core::ReadOnlyResponse::Battery(readback),
                        ),
                    ));
                }
            }
        }

        let mut host = cutout_core::HostSession::new(TwoPages);
        host.tick(MonotonicTimestamp::new(1_000));
        let events: Vec<_> = host
            .drain_outputs()
            .into_iter()
            .filter_map(|output| match output {
                SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                    cutout_core::ReadOnlyResponse::Battery(readback),
                )) => Some(readback),
                _ => None,
            })
            .collect();
        let summary = host.session_state().telemetry().bms.observation_summary();

        assert_eq!(events.len(), 2);
        assert_eq!(
            events
                .iter()
                .map(cutout_core::BatteryReadback::observation_event_sequence)
                .collect::<Vec<_>>(),
            vec![Some(0), Some(1)]
        );
        assert_eq!(
            events
                .iter()
                .map(cutout_core::BatteryReadback::observed_at)
                .collect::<Vec<_>>(),
            vec![
                Some(MonotonicTimestamp::new(1_000)),
                Some(MonotonicTimestamp::new(1_000))
            ]
        );
        assert_eq!(summary.observed_count, 30);
    }

    const fn write_len(value: u16) -> TransportWriteLimit {
        TransportWriteLimit::from_bytes(value)
    }

    const fn write_len_dto(value: u16) -> TransportWriteLimit {
        TransportWriteLimit::from_bytes(value)
    }

    #[test]
    fn concrete_aero_session_drives_link_up_and_drains_owned_outputs() {
        let mut session = ConcreteAeroBenignControlSession::new();

        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });

        assert!(session.drain_outputs().iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Subscribe { channel })
                if *channel == VETERAN_DATA_CHANNEL
        )));
    }

    #[test]
    fn concrete_falcon_session_maps_command_dto_to_write_output() {
        let mut session = ConcreteFalconBenignControlSession::new();
        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });
        let _ = session.drain_outputs();

        session.ingest(&OwnedSessionInput::Command(DeviceCommand::RequestIdentity));

        assert!(session.drain_outputs().iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { channel, bytes, .. })
                if *channel == BEGODE_DATA_CHANNEL && bytes.as_slice() == b"N"
        )));
    }

    #[test]
    fn concrete_aero_session_refuses_generic_lights_without_a_verified_frame() {
        let mut session = ConcreteAeroBenignControlSession::new();

        let result = session.ingest_checked(&OwnedSessionInput::Command(DeviceCommand::SetLights(
            cutout_core::LightState::On,
        )));

        assert!(!result.outputs.iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { channel, bytes, .. })
                if *channel == VETERAN_DATA_CHANNEL
                    && bytes.as_slice() == hex_literal::hex!("4c6b41700d0180800157ed3bd5")
        )));
    }

    #[test]
    fn failed_rearm_revokes_the_previous_stationary_write_authorization() {
        let mut session = ConcreteAeroBenignControlSession::new();
        ingest_stationary_aero(&mut session, 10);
        assert!(session.arm_settings_writes(RideOperatingState::Parked, Some(0), 10));
        assert!(!session.arm_settings_writes(RideOperatingState::Riding, Some(501), 11));

        let result = session.ingest_checked(&OwnedSessionInput::Command(
            DeviceCommand::InvokeAction(cutout_core::DeviceActionRequest {
                id: cutout_core::DeviceActionId::GyroCalibration,
                step: cutout_core::DeviceActionStep::PrepareGyroCalibration,
            }),
        ));

        assert_eq!(
            result.error,
            Some(ConcreteSessionErrorDto::CommandRefused {
                refusal: ControlRefusal {
                    command: CommandKind::GyroCalibration,
                    safety_class: SafetyClass::StationaryOnly,
                    reason: ControlRefusalReason::MissingArm,
                }
            })
        );
        assert!(result.outputs.iter().all(|output| !matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { .. })
        )));
    }

    fn ingest_stationary_aero(session: &mut super::ConcreteAeroBenignControlSession, at: u64) {
        let _ = session.ingest_checked(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(at),
            max_write_len: Some(write_len_dto(185)),
        });
        let frame = hex_literal::hex!(
            "dc5a5c532a7c000000000000ab41001700000cff\
             000000000226021ca8f607801afa000080c80000\
             808080808080022880803080800e310e310e2f0e\
             2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e\
             310e2e9e05e3ad"
        );
        let _ = session.ingest_checked(&OwnedSessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: frame.to_vec(),
            monotonic_ms: ms(at),
        });
    }

    #[test]
    fn concrete_settings_arm_requires_fresh_observed_speed() {
        let mut session = ConcreteAeroBenignControlSession::new();
        assert!(!session.arm_settings_writes(RideOperatingState::Parked, Some(0), 10));
        ingest_stationary_aero(&mut session, 20);
        assert!(session.arm_settings_writes(RideOperatingState::Parked, Some(0), 20));
        let _ = session.ingest_checked(&OwnedSessionInput::Tick {
            monotonic_ms: ms(60_000),
        });
        assert!(!session.arm_settings_writes(RideOperatingState::Parked, Some(0), 60_000));
        let result = session.ingest_checked(&OwnedSessionInput::Command(
            DeviceCommand::InvokeAction(cutout_core::DeviceActionRequest {
                id: cutout_core::DeviceActionId::GyroCalibration,
                step: cutout_core::DeviceActionStep::PrepareGyroCalibration,
            }),
        ));
        assert!(result.error.is_some());
        assert!(result.outputs.iter().all(|output| !matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { .. })
        )));
    }

    #[test]
    fn aero_settings_arm_accepts_fresh_charging_evidence_without_moving() {
        let mut session = ConcreteAeroBenignControlSession::new();
        let _ = session.ingest_checked(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(10),
            max_write_len: Some(write_len_dto(185)),
        });
        let mut frame = hex_literal::hex!(
            "dc5a5c532a7c000000000000ab41001700000cff\
             000000000226021ca8f607801afa000080c80000\
             808080808080022880803080800e310e310e2f0e\
             2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e\
             310e2e9e05e3ad"
        );
        frame[22..24].copy_from_slice(&1_u16.to_be_bytes());
        let length = usize::from(frame[3]);
        let crc = crc32fast::hash(&frame[..length]);
        frame[length..].copy_from_slice(&crc.to_be_bytes());
        let _ = session.ingest_checked(&OwnedSessionInput::Notification {
            service: None,
            channel: VETERAN_DATA_CHANNEL,
            bytes: frame.to_vec(),
            monotonic_ms: ms(20),
        });

        assert!(session.arm_settings_writes(RideOperatingState::Charging, Some(0), 20));
        assert!(!session.arm_settings_writes(RideOperatingState::Charging, Some(501), 20));
        assert!(!session.arm_settings_writes(RideOperatingState::Charging, Some(0), 60_000));
    }

    #[test]
    fn bms_refresh_does_not_renew_settings_speed_evidence() {
        let mut session = ConcreteFalconBenignControlSession::new();
        let _ = session.ingest_checked(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(10),
            max_write_len: Some(write_len_dto(185)),
        });
        let mut ride = hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a");
        ride[4..6].copy_from_slice(&[0, 0]);
        let _ = session.ingest_checked(&OwnedSessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: ride.to_vec(),
            monotonic_ms: ms(20),
        });
        assert!(session.arm_settings_writes(RideOperatingState::Parked, Some(0), 20));
        let bms = hex_literal::hex!("55aa271000000320ff9c0019001a0190000001035a5a5a5a");
        let _ = session.ingest_checked(&OwnedSessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: bms.to_vec(),
            monotonic_ms: ms(60_000),
        });
        assert!(!session.arm_settings_writes(RideOperatingState::Parked, Some(0), 60_000));
    }

    #[test]
    fn concrete_falcon_session_maps_set_lights_to_control_write() {
        let mut session = ConcreteFalconBenignControlSession::new();

        let result = session.ingest_checked(&OwnedSessionInput::Command(DeviceCommand::SetLights(
            cutout_core::LightState::Off,
        )));

        assert_eq!(result.error, None);
        assert!(result.outputs.iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { bytes, .. })
                if bytes.as_slice() == b"E"
        )));
    }

    #[test]
    fn activating_local_geometry_invalidates_pending_controller_speed_until_real_values() {
        assert_local_geometry_activation(false);
    }

    #[test]
    fn deadline_only_activation_invalidates_pending_controller_speed_until_real_values() {
        assert_local_geometry_activation(true);
    }

    fn assert_local_geometry_activation(deadline_only: bool) {
        let reported = cutout_core::VescDrivetrain::parse("100", "7", "1").unwrap();
        let mut session = super::VescReadOnlySession::with_board_profile(
            crate::VescBoardProfile::from_speed_geometry(reported.geometry()),
        );
        let local = cutout_core::VescDrivetrain::parse("90", "7", "2.5").unwrap();
        session.configure_user_drivetrain(local);
        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: None,
        });
        session.ingest(&OwnedSessionInput::CommandAt {
            command: DeviceCommand::RequestTelemetry,
            monotonic_ms: ms(1),
        });
        let query = session
            .host
            .drain_outputs()
            .into_iter()
            .find_map(|output| match output {
                cutout_core::SessionOutput::Transport(cutout_core::TransportAction::Write {
                    bytes,
                    ..
                }) => bytes.application_query(),
                _ => None,
            })
            .expect("startup owns the bounded application query");
        assert!(session.record_application_query_transport(
            query.id,
            0,
            1,
            cutout_core::ApplicationQueryTransportStatus::Submitted,
            MonotonicTimestamp::new(1),
        ));
        let values = vec![
            2, 23, 50, 0, 0, 1, 143, 1, 184, 1, 134, 0, 0, 8, 52, 0, 0, 4, 216, 0, 0, 39, 16, 1,
            242, 169, 202, 3,
        ];
        session.ingest(&OwnedSessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: values.clone(),
            monotonic_ms: ms(100),
        });
        let pending = session.current_snapshot();
        assert_eq!(
            session.application_discovery(),
            crate::VescApplicationDiscovery::Pending
        );
        assert!(pending.speed.is_some());
        assert_eq!(pending.speed_observed_at_ms, Some(ms(100)));
        assert_eq!(pending.voltage.unwrap().value.as_millivolts(), 49_800);
        if deadline_only {
            session.advance_application_query_deadlines(MonotonicTimestamp::new(3_000));
        } else {
            session.ingest(&OwnedSessionInput::Tick {
                monotonic_ms: ms(3_000),
            });
        }
        assert_eq!(
            session.application_discovery(),
            crate::VescApplicationDiscovery::Absent
        );
        let activated = session.current_snapshot();
        assert_eq!(activated.speed, None);
        assert_eq!(activated.speed_observed_at_ms, None);
        assert_eq!(activated.at_ms, pending.at_ms);
        assert_eq!(activated.voltage, pending.voltage);
        assert_eq!(
            activated.voltage_observed_at_ms,
            pending.voltage_observed_at_ms
        );
        assert_eq!(activated.motor_current, pending.motor_current);
        assert_eq!(activated.battery_current, pending.battery_current);
        assert_eq!(
            activated.battery_current_observed_at_ms,
            pending.battery_current_observed_at_ms
        );
        session.ingest(&OwnedSessionInput::Notification {
            service: None,
            channel: VESC_NOTIFY_CHANNEL,
            bytes: values,
            monotonic_ms: ms(3_001),
        });
        let measured = session.current_snapshot();
        assert_eq!(
            measured.speed.unwrap().value.as_millimetres_per_second(),
            2_695
        );
        assert_eq!(measured.speed_observed_at_ms, Some(ms(3_001)));
        assert_ne!(measured.speed, pending.speed);
    }

    #[test]
    fn vesc_read_only_session_subscribes_on_link_up() {
        let mut session = VescReadOnlySession::new();

        let result = session.ingest_checked(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });

        assert_eq!(result.error, None);
        assert!(result.outputs.iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Subscribe { channel })
                if *channel == VESC_NOTIFY_CHANNEL
        )));
    }

    #[test]
    fn checked_ingest_surfaces_unsupported_command_as_error_dto() {
        let mut session = ConcreteFalconBenignControlSession::new();
        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });
        let _ = session.drain_outputs();

        let result = session.ingest_checked(&OwnedSessionInput::Command(DeviceCommand::SoundHorn));

        let expected_refusal = ControlRefusal {
            command: CommandKind::SoundHorn,
            safety_class: SafetyClass::BenignControl,
            reason: ControlRefusalReason::UnsupportedCommand,
        };
        assert_eq!(
            result.error,
            Some(ConcreteSessionErrorDto::CommandRefused {
                refusal: expected_refusal
            })
        );
        assert!(result.outputs.iter().all(|output| !matches!(
            output,
            SessionOutput::Transport(TransportAction::Write { .. })
        )));
    }

    #[test]
    fn falcon_profile_constructor_rejects_unsupported_profile_with_error_dto() {
        assert_eq!(
            ConcreteFalconBenignControlSession::try_new(ConcreteFalconProfileDto::Unsupported)
                .expect_err("unsupported profile should return typed error"),
            ConcreteSessionErrorDto::UnsupportedFalconProfile {
                profile: ConcreteFalconProfileDto::Unsupported
            }
        );
    }

    #[test]
    fn falcon_profile_constructor_accepts_default_profile() {
        let mut session =
            ConcreteFalconBenignControlSession::try_new(ConcreteFalconProfileDto::Default)
                .expect("default Falcon profile should construct");

        let result = session.ingest_checked(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });

        assert_eq!(result.error, None);
        assert!(result.outputs.iter().any(|output| matches!(
            output,
            SessionOutput::Transport(TransportAction::Subscribe { channel })
                if *channel == BEGODE_DATA_CHANNEL
        )));
    }

    #[test]
    fn concrete_session_exposes_snapshot_and_diagnostics_dtos() {
        let mut session = ConcreteFalconBenignControlSession::new();
        let channel = BEGODE_DATA_CHANNEL;
        let mut malformed = hex_literal::hex!("55aa17750538007602eefb64f4941481000900185a5a5a5a");
        malformed[20] = 0;

        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });
        let _ = session.drain_outputs();

        session.ingest(&OwnedSessionInput::Notification {
            service: None,
            channel,
            bytes: malformed.to_vec(),
            monotonic_ms: ms(42),
        });

        assert_eq!(session.current_snapshot().at_ms, None);
        assert_eq!(
            session.diagnostics().malformed_frames,
            ParserDiagnosticCount::from_events(1)
        );
        assert!(session.drain_outputs().iter().any(|output| {
            matches!(
                output,
                SessionOutput::Event(DeviceEvent::DiagnosticError(_))
            )
        }));
    }

    #[test]
    fn concrete_falcon_does_not_project_placeholder_bms_temperature() {
        let mut session = ConcreteFalconBenignControlSession::new();
        session.ingest(&OwnedSessionInput::LinkUp {
            monotonic_ms: ms(1),
            max_write_len: Some(write_len_dto(185)),
        });
        let _ = session.drain_outputs();

        session.ingest(&OwnedSessionInput::Notification {
            service: None,
            channel: BEGODE_DATA_CHANNEL,
            bytes: hex_literal::hex!("55aa271000000320ff9c0019001a0190000001035a5a5a5a").to_vec(),
            monotonic_ms: ms(42),
        });

        let temperature = session
            .drain_outputs()
            .into_iter()
            .find_map(|output| match output {
                SessionOutput::Event(DeviceEvent::ReadOnlyResponse(
                    cutout_core::ReadOnlyResponse::Battery(readback),
                )) => readback
                    .page()
                    .and_then(|page| page.battery().temperature)
                    .map(|temperature| temperature.value.as_millicelsius()),
                _ => None,
            });

        assert_eq!(temperature, None);
        assert_eq!(session.current_snapshot().battery_temperature, None);
    }

    #[test]
    fn concrete_session_accepts_core_link_info_roundtrip_inputs() {
        let mut session = ConcreteFalconBenignControlSession::new();
        let link = LinkInfo {
            monotonic_ms: MonotonicTimestamp::new(7),
            max_write_len: Some(write_len(20)),
        };

        session.ingest(&OwnedSessionInput::from(cutout_core::SessionInput::LinkUp(
            link,
        )));

        assert_ne!(session.drain_outputs().len(), 0);
    }
}
