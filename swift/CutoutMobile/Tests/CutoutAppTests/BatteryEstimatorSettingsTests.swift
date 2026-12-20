import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

@MainActor
final class BatteryEstimatorSettingsTests: XCTestCase {
    private static let vescReply = Data([
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ])

    private static let expectedLocalization: [(key: String, en: String, es: String)] = [
        ("battery.estimator.title", "Battery estimator", "Estimador de batería"),
        ("battery.estimator.screen_title", "Battery", "Batería"),
        ("battery.estimator.series_cells", "Series cells", "Celdas en serie"),
        ("battery.setup.capacity_short", "Capacity", "Capacidad"),
        (
            "battery.estimator.off_hint",
            "Adjust for voltage dips under load and track charge used. Only on this phone.",
            "Compensa las caídas de voltaje y calcula la carga consumida. Solo en este teléfono."
        ),
        (
            "battery.estimator.paused.confirm_pack",
            "Paused until you confirm this pack.",
            "En pausa hasta que confirmes esta batería."
        ),
        (
            "battery.estimator.paused.stale",
            "Paused. Waiting for fresh voltage and current.",
            "En pausa. Esperando lecturas de voltaje y corriente."
        ),
        (
            "battery.estimator.save_error",
            "Couldn’t save battery estimator settings.",
            "No se pudieron guardar los ajustes del estimador de batería."
        ),
        ("battery.estimator.phase.esr", "Sag correction · ESR", "Caída de tensión · ESR"),
        ("battery.estimator.phase.coulomb", "Charge counting", "Conteo de carga"),
        ("battery.estimator.phase.ocv", "OCV learning", "Aprendizaje OCV"),
        ("battery.estimator.status.active", "Active", "Activo"),
        ("battery.estimator.status.collecting", "Collecting data", "Recopilando datos"),
        ("battery.estimator.status.learning", "Learning", "Aprendiendo"),
        ("battery.estimator.status.inactive", "Not used", "No se usa"),
        ("battery.estimator.status.paused", "Paused", "En pausa"),
        ("battery.estimator.status.needs_cells", "Needs cell count", "Falta el número de celdas"),
        ("battery.estimator.status.needs_capacity", "Enter capacity", "Indica la capacidad"),
        ("battery.estimator.status.needs_chemistry", "Choose chemistry", "Elige la química"),
        ("battery.estimator.status.needs_profile", "Needs pack profile", "Falta el perfil"),
        (
            "battery.estimator.hint.choose_chemistry",
            "Choose the battery chemistry to check which estimates are available.",
            "Elige la química para ver las estimaciones disponibles."
        ),
        (
            "battery.estimator.hint.choose_chemistry_and_wh",
            "Choose the chemistry and enter Wh to check charge counting and OCV support.",
            "Elige la química e indica los Wh para comprobar el conteo de carga y el OCV."
        ),
        ("battery.estimator.how_it_works", "How it works", "Cómo funciona"),
        (
            "battery.estimator.how_it_works.esr_coulomb",
            "ESR corrects voltage dips when the motor draws power. Coulomb counting tracks charge in and out of the battery.",
            "La ESR corrige las caídas de voltaje bajo carga. El conteo de culombios mide la carga que entra y sale."
        ),
        (
            "battery.estimator.how_it_works.ocv",
            "Open-circuit voltage (OCV) learning uses resting readings from supported Li-ion and LiPo packs.",
            "El aprendizaje del voltaje en circuito abierto (OCV) usa lecturas en reposo de baterías Li-ion y LiPo compatibles."
        ),
        ("battery.estimator.detail.measured_voltage", "Measured voltage", "Voltaje medido"),
        ("battery.estimator.detail.corrected_voltage", "Sag-corrected voltage", "Voltaje compensado"),
        ("battery.estimator.detail.reported_charge", "Reported charge", "Carga indicada"),
        ("battery.estimator.detail.sag_adjusted_charge", "Sag-adjusted charge", "Carga compensada"),
        ("battery.estimator.detail.counted_charge", "Counted charge", "Carga calculada"),
        ("battery.estimator.detail.remaining_energy", "Remaining energy", "Energía restante"),
        ("battery.estimator.detail.estimated_ocv", "Estimated OCV", "OCV estimado"),
        ("battery.estimator.summary.reported", "Reported", "Indicada"),
        ("battery.estimator.summary.estimated", "Estimated", "Estimada"),
        ("battery.estimator.chemistry.label", "Chemistry", "Química"),
        ("battery.estimator.chemistry.unknown", "Unknown", "Desconocida"),
        ("battery.estimator.chemistry.li_ion", "Li-ion", "Li-ion"),
        ("battery.estimator.chemistry.li_po", "LiPo", "LiPo"),
        ("battery.estimator.chemistry.lifepo4", "LiFePO4", "LiFePO4"),
        ("battery.estimator.chemistry.lead_acid", "Lead-acid", "Plomo-ácido"),
        ("battery.estimator.details_header", "Battery details", "Datos de la batería"),
        (
            "battery.estimator.moving_hint",
            "Stop to edit battery settings.",
            "Detente para editar los ajustes de batería."
        ),
    ]

    func testLocalizationKeysResolveInEnglishAndSpanish() throws {
        let catalogURL = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("Apps/CutoutApp/Localizable.xcstrings")
        let catalog = try JSONDecoder().decode(StringCatalog.self, from: Data(contentsOf: catalogURL))

        let enBundle =
            appLocalizationBundle
            .path(forResource: "en", ofType: "lproj")
            .flatMap(Bundle.init(path:))
        let esBundle =
            appLocalizationBundle
            .path(forResource: "es", ofType: "lproj")
            .flatMap(Bundle.init(path:))

        for entry in Self.expectedLocalization {
            let record = try XCTUnwrap(catalog.strings[entry.key], "Missing catalog key \(entry.key)")
            let enUnit = try XCTUnwrap(record.localizations["en"]?.stringUnit, "Missing en for \(entry.key)")
            let esUnit = try XCTUnwrap(record.localizations["es"]?.stringUnit, "Missing es for \(entry.key)")
            XCTAssertEqual(enUnit.state, "translated", entry.key)
            XCTAssertEqual(esUnit.state, "translated", entry.key)
            XCTAssertFalse(enUnit.value.isEmpty, entry.key)
            XCTAssertFalse(esUnit.value.isEmpty, entry.key)
            XCTAssertEqual(enUnit.value, entry.en, entry.key)
            XCTAssertEqual(esUnit.value, entry.es, entry.key)

            XCTAssertNotEqual(localizedAppText(entry.key), entry.key, entry.key)
            if let enBundle {
                XCTAssertEqual(
                    enBundle.localizedString(forKey: entry.key, value: nil, table: "Localizable"),
                    entry.en,
                    entry.key
                )
            }
            if let esBundle {
                XCTAssertEqual(
                    esBundle.localizedString(forKey: entry.key, value: nil, table: "Localizable"),
                    entry.es,
                    entry.key
                )
            }
        }
    }

    func testEstimatorToggleHiddenWhenDeviceIneligibleAndOffByDefaultWhenEligible() async throws {
        let (directory, database) = try openTempDatabase(label: "eligibility")
        defer {
            try? database.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }
        let defaults = try makeIsolatedDefaults(label: "eligibility")
        defer { defaults.domainCleanup() }

        let session = CutoutSessionStateHandle.withDatabase(database: database)
        let driver = BatteryEstimatorDriverSpy(rideSessionStateHandle: session)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults.defaults),
            garageDatabase: database
        )
        model.start()

        // Unconnected session is ineligible and reports unsupported statuses.
        model.startBatteryEstimatorObservationIfNeeded()
        let initial = try await waitForBatteryEstimatorSummary(model)
        XCTAssertFalse(initial.eligibility.showInSettings)
        XCTAssertEqual(initial.eligibility.maxSupportedTier, .ineligible)
        XCTAssertEqual(initial.esrStatus, .unsupported)
        XCTAssertEqual(initial.coulombStatus, .unsupported)
        XCTAssertEqual(initial.ocvStatus, .unsupported)

        // VESC without verified signed battery current keeps the toggle hidden.
        let noCurrentId = "vesc-no-current"
        let noCurrentToken = try connectVesc(
            session: session,
            platformIdentifier: noCurrentId,
            profile: makeVescProfile(
                batteryType: .liIon,
                reportsBatteryCurrent: false,
                includeChargeProfile: true
            ),
            atMs: 1
        )
        ingestVescValues(
            session: session,
            token: noCurrentToken,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 100
        )
        driver.nowValue = 100
        model.device.deviceSessionSnapshot = session.deviceSessionSnapshot()
        model.startBatteryEstimatorObservationIfNeeded()

        let ineligible = try await waitForBatteryEstimatorSummary(model) { !$0.eligibility.showInSettings }
        XCTAssertFalse(ineligible.eligibility.showInSettings)
        XCTAssertEqual(ineligible.eligibility.maxSupportedTier, .ineligible)
        XCTAssertEqual(ineligible.esrStatus, .unsupported)

        // VESC with verified signed battery current reveals the toggle, defaulted off.
        let eligibleId = "vesc-with-current"
        let eligibleToken = try connectVesc(
            session: session,
            platformIdentifier: eligibleId,
            profile: makeVescProfile(
                batteryType: .liIon,
                reportsBatteryCurrent: true,
                includeChargeProfile: true
            ),
            atMs: 200
        )
        ingestVescValues(
            session: session,
            token: eligibleToken,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 300
        )
        driver.nowValue = 300
        model.device.deviceSessionSnapshot = session.deviceSessionSnapshot()
        model.startBatteryEstimatorObservationIfNeeded()

        let eligible = try await waitForBatteryEstimatorSummary(model) { $0.eligibility.showInSettings }
        XCTAssertTrue(eligible.eligibility.showInSettings)
        XCTAssertFalse(eligible.enabled)
        XCTAssertFalse(eligible.active)
        XCTAssertEqual(eligible.esrStatus, .inactive)
        XCTAssertEqual(eligible.coulombStatus, .inactive)
        XCTAssertEqual(eligible.ocvStatus, .inactive)
        XCTAssertNil(model.batteryEstimatorPreferences)
        XCTAssertNil(model.batteryEstimatorError)
    }

    func testEstimatorSaveFailurePreservesPriorStateAndSurfacesError() async throws {
        let (directory, database) = try openTempDatabase(label: "save-failure")
        defer {
            try? database.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }
        let defaults = try makeIsolatedDefaults(label: "save-failure")
        defer { defaults.domainCleanup() }

        let session = CutoutSessionStateHandle.withDatabase(database: database)
        let driver = BatteryEstimatorDriverSpy(rideSessionStateHandle: session)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults.defaults),
            garageDatabase: database
        )
        model.start()

        let deviceId = "vesc-save-error"
        let token = try connectVesc(
            session: session,
            platformIdentifier: deviceId,
            profile: makeVescProfile(
                batteryType: .other,
                reportsBatteryCurrent: true,
                includeChargeProfile: true
            ),
            atMs: 1
        )
        ingestVescValues(
            session: session,
            token: token,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 100
        )
        model.device.deviceSessionSnapshot = session.deviceSessionSnapshot()
        driver.nowValue = 100
        model.startBatteryEstimatorObservationIfNeeded()

        let before = try await waitForBatteryEstimatorSummary(model) { $0.eligibility.showInSettings }
        XCTAssertTrue(before.eligibility.showInSettings)
        XCTAssertFalse(before.enabled)
        XCTAssertNil(model.batteryEstimatorPreferences)
        XCTAssertNil(model.batteryEstimatorError)

        // Closing the backing SQLite handle forces persistence writes to fail.
        try database.shutdown()

        let enableSaved = await model.setBatteryEstimatorEnabled(true)
        XCTAssertFalse(enableSaved)
        XCTAssertNil(model.batteryEstimatorPreferences)
        XCTAssertEqual(model.batteryEstimatorSummary?.enabled, false)
        XCTAssertEqual(model.batteryEstimatorSummary?.active, false)
        XCTAssertNotNil(model.batteryEstimatorError)

        let chemistrySaved = await model.setBatteryEstimatorChemistry(.liPo)
        XCTAssertFalse(chemistrySaved)
        XCTAssertNil(model.batteryEstimatorPreferences)
        XCTAssertNotNil(model.batteryEstimatorError)
    }

    func testChemistrySelectionUpdatesEstimatorStatusesForLiPoLiIonLiFePO4LeadAcidAndUnknown() async throws {
        let (directory, database) = try openTempDatabase(label: "chemistry")
        defer {
            try? database.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }
        let defaults = try makeIsolatedDefaults(label: "chemistry")
        defer { defaults.domainCleanup() }

        let session = CutoutSessionStateHandle.withDatabase(database: database)
        let driver = BatteryEstimatorDriverSpy(rideSessionStateHandle: session)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults.defaults),
            garageDatabase: database
        )
        model.start()

        let deviceId = "vesc-chemistry"
        let token = try connectVesc(
            session: session,
            platformIdentifier: deviceId,
            profile: makeVescProfile(
                batteryType: .liIon,
                reportsBatteryCurrent: true,
                includeChargeProfile: true
            ),
            atMs: 1
        )
        ingestVescValues(
            session: session,
            token: token,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 100
        )
        model.device.deviceSessionSnapshot = session.deviceSessionSnapshot()
        driver.nowValue = 100
        model.startBatteryEstimatorObservationIfNeeded()

        let enabled = await model.setBatteryEstimatorEnabled(true)
        XCTAssertTrue(enabled)
        XCTAssertNil(model.batteryEstimatorError)

        let cases:
            [(
                chemistry: MobileBatteryEstimatorChemistryDto?,
                expectsCoulomb: Bool,
                expectsOcvLearning: Bool,
                expectedOcvStatus: MobileBatteryEstimatorSubsystemStatusDto
            )] = [
                (.liPo, true, true, .learning),
                (.liIon, true, true, .learning),
                (.liFePo4, true, false, .inactive),
                (.leadAcid, false, false, .inactive),
                (nil, false, false, .needsChemistry),
            ]

        for entry in cases {
            let label = entry.chemistry.map { "\($0)" } ?? "unknown"
            let saved = await model.setBatteryEstimatorChemistry(entry.chemistry)
            XCTAssertTrue(saved, label)
            XCTAssertNil(model.batteryEstimatorError, label)
            XCTAssertEqual(model.batteryEstimatorPreferences?.chemistryOverride, entry.chemistry, label)

            let projection = try await waitForBatteryEstimatorSummary(model, label: label) {
                $0.enabled && $0.ocvStatus == entry.expectedOcvStatus
                    && $0.eligibility.resolvedChemistry == (entry.chemistry ?? .unknown)
            }
            XCTAssertTrue(projection.enabled, label)
            XCTAssertTrue(projection.active, label)
            XCTAssertEqual(projection.eligibility.resolvedChemistry, entry.chemistry ?? .unknown, label)
            XCTAssertEqual(projection.eligibility.supportsOcvLearning, entry.expectsOcvLearning, label)
            XCTAssertEqual(projection.ocvStatus, entry.expectedOcvStatus, label)

            switch entry.chemistry {
            case .liPo, .liIon, .liFePo4:
                XCTAssertTrue(entry.expectsCoulomb, label)
                XCTAssertTrue(
                    projection.coulombStatus == .collectingData || projection.coulombStatus == .active,
                    "Unexpected coulomb status \(projection.coulombStatus) for \(label)"
                )
            case .leadAcid:
                XCTAssertEqual(projection.coulombStatus, .inactive, label)
            case nil, .unknown:
                XCTAssertEqual(projection.coulombStatus, .needsChemistry, label)
            }
        }
    }

    func testObserverCancellationAndStaleGenerationCannotOverwriteNewSession() async throws {
        let defaults = try makeIsolatedDefaults(label: "observer-fence")
        defer { defaults.domainCleanup() }

        let session = CutoutSessionStateHandle()
        let driver = BatteryEstimatorDriverSpy(rideSessionStateHandle: session)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults.defaults),
            garageDatabase: nil
        )
        let gate = AsyncSnapshotGate()
        driver.observeHandler = { _ in
            await gate.next()
        }

        model.startBatteryEstimatorObservationIfNeeded()
        await gate.waitForWaiterCount(1)

        // Disconnecting cancels the previous observer task and clears estimator state.
        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)
        XCTAssertNil(model.batteryEstimatorSummary)
        XCTAssertNil(model.batteryEstimatorDetails)

        // Resuming the cancelled waiter with a stale snapshot must not repopulate the model.
        let staleSnapshot = makeEstimatorSnapshot(
            generation: 0,
            summaryRevision: 5,
            detailsRevision: 5,
            enabled: true,
            observedVoltageMv: 50_000
        )
        await gate.resumeOldest(with: staleSnapshot)
        try await Task.sleep(for: .milliseconds(20))
        XCTAssertNil(model.batteryEstimatorSummary)
        XCTAssertNil(model.batteryEstimatorDetails)

        // Start observing a fresh session and verify backwards generation and regressing revisions
        // are ignored while details-only updates leave summary untouched.
        let freshGate = AsyncSnapshotGate()
        let otherSession = CutoutSessionStateHandle()
        let otherDriver = BatteryEstimatorDriverSpy(rideSessionStateHandle: otherSession)
        otherDriver.observeHandler = { _ in
            await freshGate.next()
        }
        let isolatedModel = CutoutAppModel(
            core: otherDriver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults.defaults),
            garageDatabase: nil
        )
        isolatedModel.startBatteryEstimatorObservationIfNeeded()
        await freshGate.waitForWaiterCount(1)
        let gen2 = makeEstimatorSnapshot(
            generation: 2,
            summaryRevision: 3,
            detailsRevision: 4,
            enabled: true,
            observedVoltageMv: 76_000
        )
        await freshGate.resumeOldest(with: gen2)
        await freshGate.waitForWaiterCount(1)
        XCTAssertEqual(isolatedModel.batteryEstimatorSummary?.enabled, true)
        XCTAssertEqual(isolatedModel.batteryEstimatorDetails?.observedVoltageMv, 76_000)

        // Backwards generation must be ignored.
        await freshGate.resumeOldest(
            with: makeEstimatorSnapshot(
                generation: 1,
                summaryRevision: 99,
                detailsRevision: 99,
                enabled: false,
                observedVoltageMv: 10_000
            )
        )
        await freshGate.waitForWaiterCount(1)
        XCTAssertEqual(isolatedModel.batteryEstimatorSummary?.enabled, true)
        XCTAssertEqual(isolatedModel.batteryEstimatorDetails?.observedVoltageMv, 76_000)

        // Detail-only revision advances details without mutating summary.
        await freshGate.resumeOldest(
            with: makeEstimatorSnapshot(
                generation: 2,
                summaryRevision: 3,
                detailsRevision: 5,
                enabled: false,  // ignored because summaryRevision did not advance
                observedVoltageMv: 77_500
            )
        )
        await freshGate.waitForWaiterCount(1)
        XCTAssertEqual(isolatedModel.batteryEstimatorSummary?.enabled, true)
        XCTAssertEqual(isolatedModel.batteryEstimatorDetails?.observedVoltageMv, 77_500)

        // Regressing revision on same generation must be ignored.
        await freshGate.resumeOldest(
            with: makeEstimatorSnapshot(
                generation: 2,
                summaryRevision: 2,
                detailsRevision: 4,
                enabled: false,
                observedVoltageMv: 60_000
            )
        )
        await freshGate.waitForWaiterCount(1)
        XCTAssertEqual(isolatedModel.batteryEstimatorSummary?.enabled, true)
        XCTAssertEqual(isolatedModel.batteryEstimatorDetails?.observedVoltageMv, 77_500)

        // Disconnect to cancel the waiting task cleanly before deinit.
        _ = await isolatedModel.disconnectTransport()
        await freshGate.resumeOldest(with: gen2)
    }

    private func makeEstimatorSnapshot(
        generation: UInt64,
        summaryRevision: UInt64,
        detailsRevision: UInt64,
        enabled: Bool,
        observedVoltageMv: UInt32?
    ) -> MobileBatteryEstimatorProjectionSnapshotDto {
        let missing = MobileBatteryEstimatorMissingInputsDto(
            seriesCells: false,
            chemistry: false,
            ratedCapacity: false
        )
        let eligibility = MobileBatteryEstimatorEligibilityDto(
            showInSettings: true,
            maxSupportedTier: .fullHybridWithOcvLearning,
            resolvedChemistry: .liIon,
            missingForVoltageSoc: missing,
            missingForCoulomb: missing,
            supportsOcvLearning: true
        )
        let summary = MobileBatteryEstimatorSummaryDto(
            enabled: enabled,
            active: enabled,
            eligibility: eligibility,
            activeMode: .esr,
            needsPackReview: false,
            esrStatus: enabled ? .active : .inactive,
            coulombStatus: enabled ? .active : .inactive,
            ocvStatus: enabled ? .learning : .inactive,
            reportedSocPercent: 68,
            selectedSocPercent: 70,
            selectedSocSource: .esrCompensatedVoltage
        )
        let details = MobileBatteryEstimatorDetailsDto(
            esrStatus: enabled ? .active : .inactive,
            coulombStatus: enabled ? .active : .inactive,
            ocvStatus: enabled ? .learning : .inactive,
            observedVoltageMv: observedVoltageMv,
            compensatedVoltageMv: nil,
            learnedEsrMilliohms: nil,
            esrRSquaredPermille: nil,
            esrFitAgeMs: nil,
            esrStatusFlags: 0,
            esrVoltageSocPercent: nil,
            coulombSocPercent: nil,
            coulombAhRemainingMilliampHours: nil,
            coulombWhRemainingMilliwattHours: nil,
            coulombAnchor: .unanchored,
            coulombUnavailable: nil,
            ocvCoveragePermille: 0,
            ocvCurveActive: false,
            ocvUpdateCount: 0,
            safetyEffectiveResistanceMilliohms: nil,
            safetyResistanceProvenance: .unavailable
        )
        return MobileBatteryEstimatorProjectionSnapshotDto(
            generation: generation,
            summaryRevision: summaryRevision,
            detailsRevision: detailsRevision,
            summary: summary,
            details: details
        )
    }

    private func waitForBatteryEstimatorSummary(
        _ model: CutoutAppModel,
        label: String = "battery estimator summary",
        where predicate: (MobileBatteryEstimatorSummaryDto) -> Bool = { _ in true }
    ) async throws -> MobileBatteryEstimatorSummaryDto {
        for _ in 0..<200 {
            if let summary = model.batteryEstimatorSummary, predicate(summary) {
                return summary
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        XCTFail("Timed out waiting for \(label)")
        throw CancellationError()
    }

    private func openTempDatabase(label: String) throws -> (URL, RideDatabaseHandle) {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "CutoutAppTests-BatteryEstimator-\(label)-\(UUID().uuidString)",
            isDirectory: true
        )
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let database = try openRideDatabase(path: directory.appendingPathComponent("rides.sqlite").path)
        return (directory, database)
    }

    private func makeIsolatedDefaults(label: String) throws -> (defaults: UserDefaults, domainCleanup: () -> Void) {
        let suiteName = "BatteryEstimatorSettingsTests.\(label).\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        return (
            defaults,
            {
                defaults.removePersistentDomain(forName: suiteName)
            }
        )
    }

    private func makeVescProfile(
        batteryType: VescBatteryType,
        reportsBatteryCurrent: Bool,
        includeChargeProfile: Bool
    ) -> VescBoardProfile {
        let chargeProfile: MobileChargeProfileDto? =
            includeChargeProfile
            ? MobileChargeProfileDto(
                sessionId: 1,
                profileId: 1,
                capacityMilliampHours: 15_000,
                capacitySource: .hardwareMeasured,
                verification: .hardwareVerified,
                chargeFlowVerification: .hardwareVerified
            )
            : nil
        return VescBoardProfile(
            motorPolePairs: 15,
            gearRatioMilli: 1_000,
            wheelCircumference: Distance(value: 2_100),
            batteryType: batteryType,
            batteryCells: 20,
            batteryParallelCells: 4,
            batteryCellModel: .unknown,
            chargeProfile: chargeProfile,
            reportsBatteryCurrent: reportsBatteryCurrent
        )
    }

    private func connectVesc(
        session: CutoutSessionStateHandle,
        platformIdentifier: String,
        profile: VescBoardProfile,
        atMs: UInt64
    ) throws -> MobileConnectionAttemptTokenDto {
        let token = try XCTUnwrap(
            session.beginConnectionAttempt(platformIdentifier: platformIdentifier, nowMs: atMs).token
        )
        _ = session.connectionLinkEstablished(token: token)
        XCTAssertTrue(session.configureConnectionVescProfile(token: token, profile: profile))
        _ = session.observeConnectionNotification(token: token, bytes: Self.vescReply)
        _ = session.resolveDeviceSession(token: token, identificationComplete: false, nowMs: atMs + 1)
        _ = session.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .linkUp,
                monotonicMs: MobileMonotonicMillisDto(milliseconds: atMs + 1),
                maxWriteLen: nil,
                channel: Data(),
                bytes: Data()
            )
        )
        return token
    }

    private func ingestVescValues(
        session: CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        voltageDecivolts: Int16,
        currentCentiamps: Int32,
        atMs: UInt64
    ) {
        let frame = vescValuesFrame(
            voltageDecivolts: voltageDecivolts,
            currentCentiamps: currentCentiamps
        )
        _ = session.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .notification,
                monotonicMs: MobileMonotonicMillisDto(milliseconds: atMs),
                maxWriteLen: nil,
                channel: BluetoothUuid.vescNordicUartNotify.bytes,
                bytes: frame
            )
        )
    }

    private func vescValuesFrame(voltageDecivolts: Int16, currentCentiamps: Int32) -> Data {
        let mask: UInt32 = (1 << 3) | (1 << 8)
        let currentBits = UInt32(bitPattern: currentCentiamps)
        let voltageBits = UInt16(bitPattern: voltageDecivolts)
        let payload: [UInt8] = [
            50,
            UInt8(truncatingIfNeeded: mask >> 24),
            UInt8(truncatingIfNeeded: mask >> 16),
            UInt8(truncatingIfNeeded: mask >> 8),
            UInt8(truncatingIfNeeded: mask),
            UInt8(truncatingIfNeeded: currentBits >> 24),
            UInt8(truncatingIfNeeded: currentBits >> 16),
            UInt8(truncatingIfNeeded: currentBits >> 8),
            UInt8(truncatingIfNeeded: currentBits),
            UInt8(truncatingIfNeeded: voltageBits >> 8),
            UInt8(truncatingIfNeeded: voltageBits),
        ]
        let crc = crc16Xmodem(payload)
        var frame = Data([2, UInt8(payload.count)])
        frame.append(contentsOf: payload)
        frame.append(contentsOf: [UInt8(crc >> 8), UInt8(truncatingIfNeeded: crc), 3])
        return frame
    }

    private func crc16Xmodem(_ bytes: [UInt8]) -> UInt16 {
        var crc: UInt16 = 0
        for byte in bytes {
            crc ^= UInt16(byte) << 8
            for _ in 0..<8 {
                if (crc & 0x8000) != 0 {
                    crc = (crc << 1) ^ 0x1021
                } else {
                    crc <<= 1
                }
            }
        }
        return crc
    }
}

private struct StringCatalog: Decodable {
    struct Entry: Decodable {
        struct Localization: Decodable {
            struct StringUnit: Decodable {
                let state: String
                let value: String
            }

            let stringUnit: StringUnit
        }

        let localizations: [String: Localization]
    }

    let strings: [String: Entry]
}

@MainActor
private final class BatteryEstimatorDriverSpy: CutoutSessionDriving {
    let rideSessionStateHandle: CutoutSessionStateHandle
    var rideMapStateHandle: MobileRideMapState? { nil }

    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)?
    var onDisplayStateChange: ((RideDisplayState) -> Void)?
    var onPhaseChange: ((SessionConnectionPresentation) -> Void)?
    var onReconnectScheduled: ((SessionConnectionRetry) -> Void)?
    var onCaptureEvent: ((CaptureEvent) -> Void)?
    var onScanStateChange: ((DevicePickerScanState) -> Void)?
    var onSettingsChange: ((DeviceSettings) -> Void)?
    var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)?
    var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)?
    var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)?
    var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)?
    var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)?
    var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)?
    var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)?
    var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)?
    var onBluetoothRestorationResolved: ((String?) -> Void)?

    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate?
    var electricUnicycleModel: ElectricUnicycleModel?
    var settings: DeviceSettings { rideSessionStateHandle.settings() }
    var nowValue: UInt64 = 0
    var observeHandler:
        ((MobileBatteryEstimatorProjectionSnapshotDto?) async -> MobileBatteryEstimatorProjectionSnapshotDto)?

    init(rideSessionStateHandle: CutoutSessionStateHandle) {
        self.rideSessionStateHandle = rideSessionStateHandle
    }

    func observeBatteryEstimatorProjection(
        after snapshot: MobileBatteryEstimatorProjectionSnapshotDto?,
        using observer: MobileBatteryEstimatorObserver
    ) async -> MobileBatteryEstimatorProjectionSnapshotDto? {
        if let observeHandler {
            return await observeHandler(snapshot)
        }
        return await withTaskCancellationHandler {
            await observer.next(
                afterGeneration: snapshot?.generation,
                afterSummaryRevision: snapshot?.summaryRevision,
                afterDetailsRevision: snapshot?.detailsRevision,
                nowMs: now().rawValue
            )
        } onCancel: {
            observer.cancel()
        }
    }

    func start() {}

    func pair(platformIdentifier _: String) -> Bool { true }

    func pair(platformIdentifier _: String, model _: ElectricUnicycleModel) -> Bool { true }

    func probe(platformIdentifier _: String) -> Bool { true }

    func recordOnly(platformIdentifier _: String, note _: String?, annotations _: [String]) -> Bool { false }

    func changeCaptureLabel(generation _: CaptureGeneration, action _: MobileCaptureLabelActionDto) throws
        -> [MobileCaptureLabelDto]
    {
        throw MobileCaptureAnnotationError.NotRecording
    }

    func recordCaptureSettingsObservation(
        generation _: CaptureGeneration, draft _: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto {
        throw MobileCaptureResearchError.NotRecording
    }

    func captureSettingsObservations(generation _: CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto] {
        throw MobileCaptureResearchError.NotRecording
    }

    func captureSettingsReadbackBatch(
        generation _: CaptureGeneration, requests _: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto] {
        throw MobileCaptureResearchError.NotRecording
    }

    func annotateCapture(key _: String, value _: String) -> Bool { false }

    func flushCapture() async -> Bool { true }

    func finishCapture() async -> Bool { false }

    func disconnectAndScan() {}

    func submitDeviceSetting(token _: ConnectionAttemptToken, id _: DeviceSettingID, value _: DeviceSettingValue) throws
    {}

    func submitDeviceAction(token _: ConnectionAttemptToken, id _: DeviceActionID) throws {}

    func now() -> MonotonicMilliseconds { MonotonicMilliseconds(nowValue) }

    func batteryEstimatorPreferences() -> MobileBatteryEstimatorPreferencesDto? {
        rideSessionStateHandle.deviceBatteryEstimatorPreferences()
    }

    func syncBatteryEstimator(deviceIdentity: String) throws {
        try rideSessionStateHandle.syncDeviceBatteryEstimatorFromDatabase(deviceIdentity: deviceIdentity)
    }

    func saveBatteryEstimatorPreferences(
        deviceIdentity: String,
        preferences: MobileBatteryEstimatorPreferencesDto
    ) throws {
        try rideSessionStateHandle.saveDeviceBatteryEstimatorPreferences(
            deviceIdentity: deviceIdentity,
            preferences: preferences
        )
    }

    func persistBatteryEstimatorState(deviceIdentity: String, updatedAtMs: UInt64) throws {
        try rideSessionStateHandle.persistDeviceBatteryEstimatorState(
            deviceIdentity: deviceIdentity,
            updatedAtMs: updatedAtMs
        )
    }

    func startRideMapGpsOnly(atMs _: UInt64, musicHistoryPolicy _: MobileMusicHistoryPolicyDto) async throws
        -> MobileRideMapSnapshotDto
    {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }

    func pauseRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws -> MobileRideMapSnapshotDto
    {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }

    func resumeRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws
        -> MobileRideMapSnapshotDto
    {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }

    func stopRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws -> MobileRideMapSnapshotDto
    {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }

    func saveRideMap(expected _: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }

    func discardRideMap(expected _: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        throw NSError(domain: "BatteryEstimatorDriverSpy", code: 1)
    }
}

private actor AsyncSnapshotGate {
    private var waiters: [CheckedContinuation<MobileBatteryEstimatorProjectionSnapshotDto, Never>] = []
    private var countWaiters: [(target: Int, continuation: CheckedContinuation<Void, Never>)] = []

    func next() async -> MobileBatteryEstimatorProjectionSnapshotDto {
        await withCheckedContinuation { continuation in
            waiters.append(continuation)
            flushCountWaiters()
        }
    }

    func waitForWaiterCount(_ target: Int) async {
        if waiters.count >= target {
            return
        }
        await withCheckedContinuation { continuation in
            countWaiters.append((target: target, continuation: continuation))
        }
    }

    func resumeOldest(with snapshot: MobileBatteryEstimatorProjectionSnapshotDto) {
        guard !waiters.isEmpty else { return }
        waiters.removeFirst().resume(returning: snapshot)
    }

    private func flushCountWaiters() {
        let ready = countWaiters.filter { waiters.count >= $0.target }
        countWaiters.removeAll { waiters.count >= $0.target }
        for waiter in ready {
            waiter.continuation.resume()
        }
    }
}
