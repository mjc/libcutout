#![cfg_attr(test, allow(clippy::disallowed_macros))]
#![allow(unsafe_code)]

#[path = "../../../tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::assert_no_allocations;

use cutout_core::{
    BatteryCurrent, BatteryEsrEstimator, BatteryEsrFilterProfile, BatteryEstimatorChemistry,
    BatteryEstimatorEngine, BatteryEstimatorMode, BatteryEstimatorPackContext,
    BatteryEstimatorSample, BatteryEstimatorSettings, BatteryEstimatorTier, BatteryLevel,
    BatteryLevelBasis, BatteryOcvCollectSample, BatteryOcvCollector, BatteryOcvLearner,
    BatterySocEstimator, BatterySocSample, Capacity, CapacitySource, CaptureRecord,
    ChargeEstimateInput, ChargeEstimator, ChargeFlow, ChargeMode, ChargeProfileIdentity,
    ChargeSessionIdentity, CommandKind, CurveMonotonicity, CurvePoint, Duration,
    EffectiveResistance, GattChannel, HostSession, LearnedResistanceTracker, LinkInfo,
    ManufacturerKey, Measured, ModelCatalog, ModelCatalogEntry, ModelKey, ModelRegistryEntry,
    ModelRuntimeRegistration, MonotonicCurveRef, MonotonicTimestamp, PackSagInput, PackTopology,
    ParserKey, ProtocolFamily, ProtocolSession, RequestKey, RequestPolicy, RequestQueue,
    RequestScheduler, RequestUrgency, ResistanceEvidence, ResistanceObservation, ResistanceSlice,
    ResistanceSurfaceRef, SeriesCount, SessionInput, SessionKey, SessionOutput, TelemetryFreshness,
    Temperature, TransportWriteLimit, UsablePackCapacity, VerificationStatus, Voltage,
    VoltageSagEstimator, VoltageSagInput, estimate_pack_sag,
};

const fn ms(value: u64) -> MonotonicTimestamp {
    MonotonicTimestamp::new(value)
}

const fn write_len(value: u16) -> TransportWriteLimit {
    TransportWriteLimit::from_bytes(value)
}

const CATALOG_GATT: [cutout_core::GattFingerprint; 1] = [cutout_core::GattFingerprint {
    service: GattChannel::from_bytes([0x11; 16]),
    characteristic: GattChannel::from_bytes([0x22; 16]),
    roles: cutout_core::GattRoles::empty()
        .with_write_without_response()
        .with_notify(),
    verification: VerificationStatus::SourceVerified,
}];

static CATALOG_REGISTRY_ENTRY: ModelRegistryEntry = ModelRegistryEntry {
    manufacturer: ManufacturerKey::new("NOSFET"),
    model: ModelKey::new("Aero"),
    protocol_family: ProtocolFamily::VeteranLeaperkimNosfet,
    advertised_name_hints: &["NF"],
    wire_model_id: None,
    battery: None,
    bms: None,
    gatt: &CATALOG_GATT,
    capabilities: cutout_core::Capabilities::from_supported_commands([
        CommandKind::RequestIdentity,
        CommandKind::RequestTelemetry,
    ]),
    verification: VerificationStatus::Inferred,
};

static CATALOG_ENTRIES: [ModelCatalogEntry; 1] = [ModelCatalogEntry {
    registry: &CATALOG_REGISTRY_ENTRY,
    registration: ModelRuntimeRegistration {
        parser: Some(ParserKey::new("veteran")),
        session: Some(SessionKey::new("nosfet-aero-read-only")),
    },
}];

#[derive(Default)]
struct NoOpSession;

impl ProtocolSession for NoOpSession {
    fn handle(&mut self, input: SessionInput<'_>, output: &mut Vec<SessionOutput>) {
        match input {
            SessionInput::LinkUp(info) => {
                output.push(SessionOutput::Event(cutout_core::DeviceEvent::LinkUp(info)));
            }
            SessionInput::LinkDown => {
                output.push(SessionOutput::Event(cutout_core::DeviceEvent::LinkDown));
            }
            SessionInput::Notification {
                service: _,
                channel,
                bytes,
                monotonic_ms,
            } => {
                output.push(SessionOutput::NotificationIngest(
                    cutout_core::NotificationIngestOutcome::ignored_wrong_channel(
                        channel,
                        cutout_core::NotificationByteLen::from_bytes(bytes.len()),
                        monotonic_ms,
                    ),
                ));
            }
            SessionInput::Tick { monotonic_ms } => {
                output.push(SessionOutput::Event(cutout_core::DeviceEvent::Tick {
                    monotonic_ms,
                }));
            }
            SessionInput::Command(_) => {}
        }
    }
}

#[test]
fn hot_paths_do_not_allocate_for_borrowed_or_bounded_inputs() {
    borrowed_or_bounded_inputs_do_not_allocate();
    large_catalog_lookup_does_not_allocate_after_setup();
    charge_estimator_update_does_not_allocate();
    voltage_sag_estimator_update_does_not_allocate();
    battery_esr_step_and_tracker_record_do_not_allocate();
    battery_ocv_hot_paths_do_not_allocate();
    battery_soc_step_does_not_allocate();
    battery_estimator_engine_step_does_not_allocate();
    battery_sag_math_hot_paths_do_not_allocate();
}

fn borrowed_or_bounded_inputs_do_not_allocate() {
    let mut link_up_host = HostSession::new(NoOpSession);
    assert_no_allocations("host link-up", || {
        link_up_host.ingest_link_up(LinkInfo {
            monotonic_ms: ms(10),
            max_write_len: Some(write_len(185)),
        });
        let drained = link_up_host.drain_outputs();

        assert_eq!(drained.len(), 1);
    });

    let mut notification_host = HostSession::new(NoOpSession);
    let notification = vec![0x11, 0x22, 0x33];
    assert_no_allocations("notification ingest", || {
        notification_host.ingest_notification_owned(
            GattChannel::from_bytes([0x22; 16]),
            notification,
            ms(20),
        );
        let drained = notification_host.drain_outputs();

        assert_eq!(drained.len(), 1);
    });

    assert_no_allocations("request queue churn", || {
        let mut queue = RequestQueue::<3>::new();
        let telemetry = cutout_core::QueuedRequest::new(
            RequestKey::new(CommandKind::RequestTelemetry),
            RequestPolicy::default(),
        );
        let identity = cutout_core::QueuedRequest::new(
            RequestKey::new(CommandKind::RequestIdentity),
            RequestPolicy::default(),
        );

        assert_eq!(queue.enqueue(telemetry), Ok(()));
        assert_eq!(queue.enqueue(identity), Ok(()));
        assert_eq!(queue.pop_next(), Some(telemetry));
        assert_eq!(queue.pop_next(), Some(identity));
        assert_eq!(queue.pop_next(), None);
    });

    assert_no_allocations("request scheduler aging churn", || {
        let mut scheduler = RequestScheduler::<3>::new();
        let telemetry = cutout_core::QueuedRequest::new(
            RequestKey::new(CommandKind::RequestTelemetry),
            RequestPolicy::default(),
        );
        let identity = cutout_core::QueuedRequest::with_urgency(
            RequestKey::new(CommandKind::RequestIdentity),
            RequestPolicy::default(),
            RequestUrgency::Critical,
        );
        let firmware = cutout_core::QueuedRequest::with_urgency(
            RequestKey::new(CommandKind::RequestFirmwareInfo),
            RequestPolicy::default(),
            RequestUrgency::Critical,
        );

        assert_eq!(scheduler.enqueue_by_urgency(telemetry), Ok(()));
        assert_eq!(scheduler.enqueue_by_urgency(identity), Ok(()));
        assert_eq!(scheduler.pop_next(), Some(identity));
        assert_eq!(scheduler.enqueue_by_urgency(firmware), Ok(()));
        assert_eq!(scheduler.pop_next(), Some(firmware));
        assert_eq!(scheduler.pop_next(), Some(telemetry));
    });

    assert_no_allocations("model catalog lookup", || {
        let catalog = ModelCatalog::new(&CATALOG_ENTRIES);
        let entry = catalog
            .find_model(ManufacturerKey::new("NOSFET"), ModelKey::new("Aero"))
            .expect("static catalog entry exists");

        assert_eq!(entry.registry.model, "Aero");
    });

    // Warm platform CPU-feature detection outside the measured steady state.
    std::hint::black_box(cutout_core::registry_entries_hash(&[
        &CATALOG_REGISTRY_ENTRY,
    ]));
    assert_no_allocations("registry fingerprint", || {
        std::hint::black_box(cutout_core::registry_entries_hash(&[]));
        std::hint::black_box(cutout_core::registry_entries_hash(&[
            &CATALOG_REGISTRY_ENTRY,
        ]));
    });

    assert_no_allocations("model catalog registration lookup", || {
        let catalog = ModelCatalog::new(&CATALOG_ENTRIES);
        let parser_entry = catalog
            .find_parser(ParserKey::new("veteran"))
            .expect("static parser registration exists");
        let session_entry = catalog
            .find_session(SessionKey::new("nosfet-aero-read-only"))
            .expect("static session registration exists");

        assert_eq!(parser_entry.model_key(), ModelKey::new("Aero"));
        assert_eq!(session_entry.model_key(), ModelKey::new("Aero"));
    });

    let mut replay_host = HostSession::new(NoOpSession);
    let mut replay_outputs = Vec::with_capacity(4);
    let replay_records = [CaptureRecord::notification(
        GattChannel::from_bytes([0x44; 16]),
        vec![0x11, 0x22, 0x33],
        ms(30),
    )];
    assert_no_allocations("borrowed replay capture notification", || {
        cutout_core::replay_capture_into(&mut replay_host, &replay_records, &mut replay_outputs);

        assert_eq!(replay_outputs.len(), 1);
    });
}

fn charge_estimator_update_does_not_allocate() {
    let mut estimator = ChargeEstimator::new();
    let capacity = UsablePackCapacity::new(
        Capacity::from_milliamp_hours(10_000),
        CapacitySource::ProtocolProfile,
        VerificationStatus::SourceAndHardwareVerified,
    );
    let update = |estimator: &mut ChargeEstimator, at: u64| {
        estimator.update(ChargeEstimateInput {
            session: ChargeSessionIdentity::new(1),
            profile: ChargeProfileIdentity::new(1),
            at: ms(at),
            observed_at: ms(at),
            battery_current: Some(Measured::reported(BatteryCurrent::current_in(2_000))),
            charge_mode: Measured::reported(ChargeMode::Charging),
            flow: Measured::reported(ChargeFlow::Charging),
            battery_level: BatteryLevelBasis::reported(Measured::reported(
                BatteryLevel::from_percent(50),
            )),
            usable_capacity: capacity,
            battery_temperature: None,
            voltage_sag: None,
            freshness: TelemetryFreshness::new(Duration::from_seconds(60)),
        })
    };

    assert_no_allocations("charge estimator update", || {
        assert!(matches!(
            update(&mut estimator, 0),
            cutout_core::ChargeEstimateState::CollectingSamples { .. }
        ));
        assert!(matches!(
            update(&mut estimator, 15_000),
            cutout_core::ChargeEstimateState::CollectingSamples { .. }
        ));
        assert!(matches!(
            update(&mut estimator, 30_000),
            cutout_core::ChargeEstimateState::Available(_)
        ));
    });
}

fn voltage_sag_estimator_update_does_not_allocate() {
    let mut estimator = VoltageSagEstimator::new();
    let update = |estimator: &mut VoltageSagEstimator, at, voltage, current| {
        estimator.update(VoltageSagInput {
            at: ms(at),
            flow: ChargeFlow::Discharging,
            voltage: Measured::reported(Voltage::from_millivolts(voltage)),
            battery_current: Measured::reported(BatteryCurrent::current_out(
                u32::try_from(current).unwrap(),
            )),
            freshness: TelemetryFreshness::new(Duration::from_seconds(30)),
        })
    };

    assert_no_allocations("voltage sag estimator update", || {
        assert_eq!(update(&mut estimator, 0, 100_000, 0), None);
        assert!(update(&mut estimator, 1_000, 99_000, 10_000).is_some());
    });
}

fn trained_ocv_learner() -> BatteryOcvLearner {
    let mut learner =
        BatteryOcvLearner::new(BatteryEstimatorChemistry::LiIon, 20, 10.0).expect("valid LiIon");
    for _ in 0..15 {
        assert!(learner.observe(4.15, 3.25, 7.8));
    }
    learner
}

fn battery_esr_step_and_tracker_record_do_not_allocate() {
    let mut esr = BatteryEsrEstimator::high_rate_local();
    let r_true = 0.08;
    let dt = 0.01;
    let v_ocv = 48.0;

    let _ = esr.step(v_ocv, 0.0, dt);
    for _ in 0..4 {
        for _ in 0..150 {
            let ib = 40.0;
            let _ = esr.step(v_ocv - ib * r_true, ib, dt);
        }
        for _ in 0..150 {
            let ib = -30.0;
            let _ = esr.step(v_ocv - ib * r_true, ib, dt);
        }
    }
    assert!(esr.is_est_valid() && esr.update_count() > 0);

    let mut tracker = LearnedResistanceTracker::new(Some(EffectiveResistance::from_milliohms(75)));

    assert_no_allocations("battery ESR step and tracker record", || {
        let discharge = esr.step(v_ocv - 40.0 * r_true, 40.0, dt);
        let regen = esr.step(v_ocv + 30.0 * r_true, -30.0, dt);
        assert!(discharge.status_flags.is_meas_valid());
        assert!(discharge.status_flags.is_est_valid());
        assert!(regen.status_flags.is_meas_valid());
        let resistance = discharge
            .effective_resistance()
            .expect("valid ESR resistance");
        assert!(tracker.record(ResistanceObservation {
            resistance,
            r_sq_permille: 900,
            soc: Some(BatteryLevel::from_percent(60)),
            temperature: Some(Temperature::from_celsius(25)),
            verification: VerificationStatus::HardwareVerified,
            observed_at: Some(ms(12_010)),
        }));
    });
}

fn battery_ocv_hot_paths_do_not_allocate() {
    let mut learner = trained_ocv_learner();
    let (_, curve) = learner.export(true);
    assert!(curve.valid);

    let mut collector = BatteryOcvCollector::new();
    let warmup_sample = BatteryOcvCollectSample {
        v_in: 79.0,
        v_comp: Some(80.0),
        i_batt_tot: 10.0,
        delta_ah_net: (10.0 * 0.1) / 3_600.0,
        dt_s: 0.1,
        meas_valid: true,
        fault_active: false,
    };
    for _ in 0..205 {
        let _ = collector.step(&mut learner, warmup_sample);
    }

    let steady_load_sample = BatteryOcvCollectSample {
        v_in: 75.0,
        v_comp: Some(76.0),
        i_batt_tot: 10.0,
        delta_ah_net: (10.0 * 0.1) / 3_600.0,
        dt_s: 0.1,
        meas_valid: true,
        fault_active: false,
    };

    assert_no_allocations("battery OCV collector, learner, and curve", || {
        let _ = collector.step(&mut learner, steady_load_sample);
        assert!(learner.observe(4.10, 3.30, 7.0));
        let eval_v = curve
            .eval_v(BatteryEstimatorChemistry::LiIon, 20, 3.80)
            .expect("valid eval_v");
        assert!(eval_v.ah_soc > 0.0 && eval_v.wh_remaining > 0.0);
        let eval_soc = curve
            .eval_soc(BatteryEstimatorChemistry::LiIon, 20, 0.50, 4.25)
            .expect("valid eval_soc");
        assert!(eval_soc.wh_level > 0.0 && eval_soc.wh_remaining > 0.0);
    });
}

fn battery_soc_step_does_not_allocate() {
    let learner = trained_ocv_learner();
    let (_, curve) = learner.export(true);
    assert!(curve.valid);

    let mut soc = BatterySocEstimator::new();
    assert!(soc.anchor_full_charge_for_pack(
        BatteryEstimatorChemistry::LiIon,
        20,
        10.0,
        Some(&curve),
    ));

    let discharge_sample = BatterySocSample {
        chemistry: BatteryEstimatorChemistry::LiIon,
        cells: 20,
        rated_ah: 10.0,
        v_in: 76.0,
        i_batt_tot: 10.0,
        delta_ah_net: None,
        dt_s: 0.1,
    };
    let idle_sample = BatterySocSample {
        i_batt_tot: 0.0,
        ..discharge_sample
    };

    assert_no_allocations("battery SoC estimator step", || {
        let discharge = soc.step(discharge_sample, Some(&curve));
        assert!(discharge.soc_fraction.is_some());
        assert!(discharge.using_learned_ocv);
        assert_eq!(discharge.unavailable_reason, None);
        let idle = soc.step(idle_sample, Some(&curve));
        assert!(idle.soc_fraction.is_some());
        assert!(idle.using_learned_ocv);
        assert_eq!(idle.unavailable_reason, None);
    });
}

fn battery_estimator_engine_step_does_not_allocate() {
    let context = BatteryEstimatorPackContext {
        pack_fingerprint: 0xBEEF_1234,
        device_reports_voltage: true,
        device_reports_signed_battery_current: true,
        chemistry: BatteryEstimatorChemistry::LiIon,
        series_cells: Some(20),
        parallel_cells: Some(4),
        rated_capacity_milliamp_hours: Some(10_000),
        baseline_pack_resistance_milliohms: Some(80),
        filter_profile: BatteryEsrFilterProfile::HighRateLocal,
    };
    let settings = BatteryEstimatorSettings {
        enabled: true,
        mode: BatteryEstimatorMode::Coulomb,
        chemistry_override: None,
        esr_override_milliohms: None,
        ocv_learning_enabled: true,
    };
    let mut engine = BatteryEstimatorEngine::new(context, settings).expect("valid engine config");
    assert!(engine.is_active());
    assert_eq!(
        engine.eligibility().max_supported_tier,
        BatteryEstimatorTier::FullHybridWithOcvLearning
    );

    let sample_at =
        |monotonic_ms: u64, voltage_mv: u32, current: BatteryCurrent| BatteryEstimatorSample {
            monotonic_ms,
            pack_voltage_mv: Some(voltage_mv),
            pack_current: Some(current),
            reported_soc: None,
            temperature: Some(Temperature::from_celsius(25)),
            fault_active: false,
            hardware_delta_ah: None,
        };

    let mut now_ms = 0_u64;
    let _ = engine.step(sample_at(now_ms, 76_000, BatteryCurrent::Zero));
    for _ in 0..4 {
        for _ in 0..150 {
            now_ms += 10;
            let _ = engine.step(sample_at(
                now_ms,
                72_800,
                BatteryCurrent::current_out(40_000),
            ));
        }
        for _ in 0..150 {
            now_ms += 10;
            let _ = engine.step(sample_at(
                now_ms,
                78_400,
                BatteryCurrent::current_in(30_000),
            ));
        }
    }
    let warmed = engine.last_projection();
    assert!(warmed.active);
    assert!(warmed.learned_esr_milliohms.is_some());
    assert!(warmed.coulomb_soc_percent.is_some());

    assert_no_allocations("battery estimator engine step", || {
        let discharge = engine.step(sample_at(
            now_ms + 10,
            72_800,
            BatteryCurrent::current_out(40_000),
        ));
        let regen = engine.step(sample_at(
            now_ms + 20,
            78_400,
            BatteryCurrent::current_in(30_000),
        ));
        assert!(discharge.active);
        assert!(discharge.learned_esr_milliohms.is_some());
        assert!(discharge.coulomb_soc_percent.is_some());
        assert!(discharge.selected_soc_percent.is_some());
        assert!(regen.active);
        assert!(regen.learned_esr_milliohms.is_some());
        assert!(regen.coulomb_soc_percent.is_some());
        assert!(regen.selected_soc_percent.is_some());
    });
}

fn battery_sag_math_hot_paths_do_not_allocate() {
    let ocv_points = [
        CurvePoint::new(0.0, 3_200.0),
        CurvePoint::new(50.0, 3_750.0),
        CurvePoint::new(100.0, 4_200.0),
    ];
    let ocv_curve =
        MonotonicCurveRef::new_with_monotonicity(&ocv_points, CurveMonotonicity::Increasing)
            .expect("valid OCV curve");
    let cold_r_points = [
        CurvePoint::new(0.0, 60.0),
        CurvePoint::new(50.0, 45.0),
        CurvePoint::new(100.0, 40.0),
    ];
    let warm_r_points = [
        CurvePoint::new(0.0, 35.0),
        CurvePoint::new(50.0, 25.0),
        CurvePoint::new(100.0, 22.0),
    ];
    let cold_r_curve = MonotonicCurveRef::new(&cold_r_points).expect("valid cold R curve");
    let warm_r_curve = MonotonicCurveRef::new(&warm_r_points).expect("valid warm R curve");
    let slices = [
        ResistanceSlice::new(Temperature::from_millicelsius(0), cold_r_curve),
        ResistanceSlice::new(Temperature::from_millicelsius(25_000), warm_r_curve),
    ];
    let surface = ResistanceSurfaceRef::new(&slices).expect("valid resistance surface");
    let topology = PackTopology::new(SeriesCount::new(20), 4).expect("valid topology");
    let input = PackSagInput {
        topology,
        soc_percent: Some(50.0),
        temperature: Some(Temperature::from_millicelsius(12_500)),
        pack_current: Some(BatteryCurrent::current_out(20_000)),
        ocv_curve,
        resistance: Some(ResistanceEvidence::Surface(surface)),
    };

    assert_no_allocations("battery sag math hot paths", || {
        let ocv_mv = ocv_curve.lookup(50.0).expect("OCV lookup succeeds");
        assert!((ocv_mv - 3_750.0).abs() < 1e-9);
        let inv_soc = ocv_curve
            .lookup_inverse(3_750.0)
            .expect("inverse OCV lookup succeeds");
        assert!((inv_soc - 50.0).abs() < 1e-9);
        let cell_r = surface
            .lookup_milliohms(Temperature::from_millicelsius(12_500), 50.0)
            .expect("surface lookup succeeds");
        assert!((cell_r - 35.0).abs() < 1e-9);
        let sag = estimate_pack_sag(&input).expect("pack sag estimate succeeds");
        assert_eq!(sag.cell_current_ma, 5_000);
        assert_eq!(sag.cell_resistance_milliohms, 35);
        assert_eq!(sag.cell_sag_mv.as_millivolts(), 175);
    });
}

fn large_catalog_lookup_does_not_allocate_after_setup() {
    let large_catalog_entries: Vec<_> = (0..1_000).map(synthetic_catalog_entry).collect();

    assert_no_allocations("large model catalog borrowed lookup", || {
        let catalog = ModelCatalog::new(&large_catalog_entries);
        let model_entry = catalog
            .find_model_names("Synthetic", "Model0999")
            .expect("synthetic model exists");

        assert_eq!(model_entry.registry.model, "Model0999");
        assert!(matches!(
            catalog.resolve_advertised_name("PEV-0999"),
            cutout_core::CatalogModelResolution::Matched(entry)
                if entry.registry.model == "Model0999"
        ));
    });
}

fn synthetic_catalog_entry(index: usize) -> ModelCatalogEntry {
    let hint = leak_static_str(format!("PEV-{index:04}"));
    let model = leak_static_str(format!("Model{index:04}"));
    let hints = Box::leak(Box::new([hint]));
    let registry = Box::leak(Box::new(ModelRegistryEntry {
        manufacturer: ManufacturerKey::new("Synthetic"),
        model: ModelKey::new(model),
        protocol_family: ProtocolFamily::VeteranLeaperkimNosfet,
        advertised_name_hints: hints,
        wire_model_id: None,
        battery: None,
        bms: None,
        gatt: &CATALOG_GATT,
        capabilities: cutout_core::Capabilities::from_supported_commands([
            CommandKind::RequestIdentity,
            CommandKind::RequestTelemetry,
        ]),
        verification: VerificationStatus::Inferred,
    }));

    ModelCatalogEntry {
        registry,
        registration: ModelRuntimeRegistration {
            parser: Some(ParserKey::new(leak_static_str(format!(
                "synthetic-parser-{index:04}"
            )))),
            session: Some(SessionKey::new(leak_static_str(format!(
                "synthetic-session-{index:04}"
            )))),
        },
    }
}

fn leak_static_str(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}
