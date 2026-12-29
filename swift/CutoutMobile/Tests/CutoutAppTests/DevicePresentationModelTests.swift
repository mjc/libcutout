import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

final class DevicePresentationModelTests: XCTestCase {
    @MainActor
    func testVerifiedVescSessionSurvivesLateDiscoveryAndStaleProgress() throws {
        let state = CutoutSessionStateHandle()
        let model = DevicePresentationModel(session: state)
        let selection = ConnectionSelection(
            platformIdentifier: "abcdef12-2222-3333-4444-555555555555", title: "Space Cadet", route: nil,
            protocolFamily: .vesc)
        let request = model.pair(
            platformIdentifier: selection.platformIdentifier, saved: selection, persistAcceptedSelection: false
        ) { _ in true }
        guard case .accepted = request else { return XCTFail("Saved selection must be admitted") }
        let token = try XCTUnwrap(
            state.beginConnectionAttempt(
                platformIdentifier: selection.platformIdentifier.uppercased(), nowMs: 1
            ).token)
        _ = state.connectionLinkEstablished(token: token)
        let beforeReply = state.connectionAttemptSnapshot()
        _ = state.observeConnectionNotification(
            token: token,
            bytes: Data([
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208, 3,
            ]))
        let admitted = state.advanceConnectionDetection(token: token, event: .evidence, nowMs: 2)
        XCTAssertEqual(admitted.action, .verified)
        let connection = admitted.session.connection
        func deliver(_ stage: MobileLinkStageDto, using snapshot: ConnectionSnapshot) {
            let view = state.applyLinkEvent(event: .progress(connection: snapshot, stage: stage))
            if view.accepted { model.refreshLink() }
        }
        XCTAssertTrue(model.connectionState.isConnected, "No screen callback is needed to enter Ride")
        deliver(.failed, using: beforeReply)
        XCTAssertTrue(model.connectionState.isConnected, "An older revision cannot demote this same token")
        deliver(.live, using: connection)
        XCTAssertTrue(model.connectionState.isConnected)
        deliver(.subscribing, using: connection)
        var retired = connection
        retired.generation += 1
        deliver(.failed, using: retired)
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "ABCDEF12-2222-3333-4444-555555555555", displayName: "VESC BLE UART",
            productCategory: "VESC",
            evidence: "VESC reply", detail: "Controller",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: "circle", protocolFamily: .vesc)
        XCTAssertTrue(model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: true))
        XCTAssertEqual(model.selectedRideTitle, "Space Cadet")
        XCTAssertEqual(model.selectedProtocolFamily, .vesc)
        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(
            model.connectionState.navigationIntent(isRecordOnlyCapture: false), .openRide(model.selectedConnectionRoute)
        )
        _ = state.disconnectConnectionAttempt()
        model.clearSelection()
        deliver(.live, using: connection)
        XCTAssertEqual(model.connectionState, .picker)
        XCTAssertNil(model.deviceSessionSnapshot)
    }

    @MainActor
    func testTuneKeepsResolvedUserVehicleTypesEditableWithoutOverridingProtocolIdentity() throws {
        let model = makeFixture()
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "controller", nowMs: 1).token)
        let connection = state.connectionAttemptSnapshot()
        model.renderFixture(
            ConnectionSelection(platformIdentifier: "controller", title: "Controller", route: nil))

        for kind in userSelectableVehicleKinds() {
            model.renderSessionFixture(
                MobileDeviceSessionSnapshotDto(
                    connection: connection,
                    identity: MobileDeviceIdentityDto(
                        protocol: .vesc, vehicleKind: kind, classificationProvenance: .userProvided,
                        classificationRequirement: .resolved, vescApplication: .absent,
                        vescApplicationQuery: .resolved, model: nil)))
            XCTAssertEqual(model.editableVehicleKindToken, token, "Saved \(kind) must remain editable from Tune")
        }

        let excluded:
            [(
                MobileProtocolFamilyDto, MobileVehicleClassificationProvenanceDto,
                MobileVehicleClassificationRequirementDto, VescApplication
            )] = [
                (.vesc, .userProvided, .pending, .pending),
                (.vesc, .unknown, .userSelectionRequired, .absent),
                (.vesc, .protocol, .resolved, .refloat),
                (.vesc, .userProvided, .resolved, .refloat),
                (.vesc, .protocol, .resolved, .absent),
                (.begodeGotway, .protocol, .resolved, .absent),
            ]
        for (protocolFamily, provenance, requirement, application) in excluded {
            model.renderSessionFixture(
                MobileDeviceSessionSnapshotDto(
                    connection: connection,
                    identity: MobileDeviceIdentityDto(
                        protocol: protocolFamily, vehicleKind: .onewheel, classificationProvenance: provenance,
                        classificationRequirement: requirement, vescApplication: application,
                        vescApplicationQuery: .resolved, model: nil)))
            XCTAssertNil(model.editableVehicleKindToken)
        }

        model.renderSessionFixture(
            MobileDeviceSessionSnapshotDto(
                connection: connection,
                identity: MobileDeviceIdentityDto(
                    protocol: .vesc, vehicleKind: .eskate, classificationProvenance: .userProvided,
                    classificationRequirement: .resolved, vescApplication: .absent,
                    vescApplicationQuery: .resolved, model: nil)))
        model.renderFixture(try XCTUnwrap(model.connectionState.selection), stage: .subscribing)
        XCTAssertNil(model.editableVehicleKindToken)
        model.renderFixture(
            ConnectionSelection(platformIdentifier: "controller", title: "Controller", route: nil))
        XCTAssertEqual(model.editableVehicleKindToken, token)
        model.renderSessionFixture(nil)
        XCTAssertNil(model.editableVehicleKindToken)
    }

    @MainActor
    func testVescPresentationUsesCanonicalIdentityRatherThanAdvertisementTitle() throws {
        let model = makeFixture()
        model.displayState = RideDisplayState()
        model.renderFixture(
            ConnectionSelection(
                platformIdentifier: "same-device", title: "Floatwheel skateboard bike", route: nil,
                protocolFamily: .vesc))
        let state = CutoutSessionStateHandle()
        let connection = state.connectionAttemptSnapshot()
        for kind in userSelectableVehicleKinds() {
            model.renderSessionFixture(
                MobileDeviceSessionSnapshotDto(
                    connection: connection,
                    identity: MobileDeviceIdentityDto(
                        protocol: .vesc, vehicleKind: kind, classificationProvenance: .userProvided,
                        classificationRequirement: .resolved, vescApplication: .absent, vescApplicationQuery: .resolved,
                        model: nil)))
            let ride = try XCTUnwrap(model.vescRideSnapshot)
            XCTAssertEqual(ride.vehicleKind, kind)
            XCTAssertEqual(ride.application, .absent)
            XCTAssertNil(ride.boardSpeed)
            XCTAssertNil(ride.footpad)
        }
        model.renderSessionFixture(nil)
        XCTAssertNil(model.vescRideSnapshot)
    }

    @MainActor
    func testControllerConfigurationDeliveryIsRevisionAndAttemptBoundAndCanClear() throws {
        let model = makeFixture()
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "first", nowMs: 1).token)
        let identity = MobileDeviceIdentityDto(
            protocol: .vesc, vehicleKind: .eskate, classificationProvenance: .protocol,
            classificationRequirement: .resolved, vescApplication: .absent,
            vescApplicationQuery: .resolved, model: nil)
        model.renderSessionFixture(
            MobileDeviceSessionSnapshotDto(
                connection: state.connectionAttemptSnapshot(), identity: identity,
                vescMotorConfigurationRevision: 1))
        let configuration = MobileVescMotorConfigurationDto(
            batteryType: .liIon, seriesCells: 20, configuredCapacityMah: 10_500,
            nominalPackVoltageMv: 74_000, ratedPackEnergyWh: 777,
            wheelDiameterMicrometres: 279_125, motorPoles: 30, gearRatioMilli: 1_250,
            drivetrainDraft: MobileVescDrivetrainDraft(
                wheelDiameterMm: "279.125", motorPolePairs: "15", motorToWheelRatio: "1.25"))
        model.fixture.controller = (token, configuration)
        XCTAssertEqual(model.vescMotorConfiguration, configuration)

        model.renderSessionFixture(
            MobileDeviceSessionSnapshotDto(
                connection: state.connectionAttemptSnapshot(), identity: identity,
                vescMotorConfigurationRevision: 2))
        model.fixture.controller = nil
        XCTAssertNil(model.vescMotorConfiguration, "A newer empty controller readback clears old facts")

        let replacement = try XCTUnwrap(
            state.beginConnectionAttempt(platformIdentifier: "replacement", nowMs: 2).token)
        model.renderSessionFixture(
            MobileDeviceSessionSnapshotDto(
                connection: state.connectionAttemptSnapshot(), identity: identity,
                vescMotorConfigurationRevision: 1))
        model.fixture.controller = (token, configuration)
        XCTAssertNil(model.vescMotorConfiguration, "A late reply from the previous attempt is rejected")
        XCTAssertEqual(replacement, model.deviceSessionSnapshot?.connection.token)
    }

    @MainActor
    func testNewPairClearsPreviousProtocolIdentityBeforeStartingTransport() {
        for identifier in ["previous-wheel", "replacement-wheel"] {
            let previous = CutoutUITestSessionFixture.euc.candidate
            let model = makeFixture()
            let row = DevicePickerRow(
                id: identifier, title: "Selected wheel", subtitle: "Protocol detection required",
                detail: "Read-only identification", state: .supported(action: "Connect"),
                symbolName: "questionmark.circle", connectionRoute: .electricUnicycle)
            model.fixture.protocolIdentityCandidate = DevicePickerDiscoveryCandidate(
                platformIdentifier: "previous-wheel", displayName: previous.displayName,
                productCategory: previous.productCategory, evidence: previous.evidence,
                detail: previous.detail, support: previous.support, symbolName: previous.symbolName)
            model.fixture.scanState = DevicePickerScanState(status: .scanning, rows: [row])

            let outcome = model.pair(
                platformIdentifier: identifier,
                persistAcceptedSelection: false
            ) { _ in
                XCTAssertNil(model.protocolIdentityCandidate)
                return true
            }

            guard case .accepted = outcome else { return XCTFail("Expected the new attempt to be accepted") }
            XCTAssertNil(model.protocolIdentityCandidate)
            XCTAssertEqual(model.selectedRideIdentifier, identifier)
        }
    }

    @MainActor
    func testNewPairPreservesFreshProtocolIdentityDeliveredDuringTransportStart() async throws {
        let suiteName = "DevicePresentationModelTests.freshProtocol.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let candidate = CutoutUITestSessionFixture.vesc.candidate
        let model = makeFixture(selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults))
        let row = candidate.pickerRow
        model.fixture.protocolIdentityCandidate = CutoutUITestSessionFixture.euc.candidate
        model.fixture.scanState = DevicePickerScanState(status: .scanning, rows: [row])

        let outcome = model.pair(
            platformIdentifier: row.id,
            persistAcceptedSelection: false
        ) { _ in
            XCTAssertNil(model.protocolIdentityCandidate)
            model.fixture.protocolIdentityCandidate = candidate
            model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: true)
            return true
        }

        guard case .accepted = outcome else { return XCTFail("Expected the new attempt to be accepted") }
        XCTAssertEqual(model.protocolIdentityCandidate, candidate)
        XCTAssertEqual(model.selectedRideIdentifier, row.id)
        XCTAssertEqual(model.selectedConnectionRoute, nil)
        await model.waitForProtocolNamePersistence()
    }

    func testConnectionStateOwnsNavigationIntent() {
        let selection = ConnectionSelection(
            platformIdentifier: "vesc-1234",
            title: "VESC",
            route: nil, protocolFamily: .vesc
        )

        XCTAssertEqual(
            ConnectionState.connected(selection).navigationIntent(isRecordOnlyCapture: false),
            .openRide(nil)
        )
        XCTAssertEqual(
            ConnectionState.retrying(
                selection,
                retry: SessionConnectionRetry(
                    platformIdentifier: selection.platformIdentifier,
                    attempt: 1,
                    deadline: MonotonicMilliseconds(0),
                    failure: .connectFailed("timed out")
                )
            ).navigationIntent(isRecordOnlyCapture: false),
            .stay
        )
        XCTAssertEqual(
            ConnectionState.failed(selection, .connectFailed("timed out")).navigationIntent(isRecordOnlyCapture: false),
            .returnToPicker
        )
        XCTAssertEqual(
            ConnectionState.picker.navigationIntent(isRecordOnlyCapture: false),
            .returnToPicker
        )
        XCTAssertEqual(
            ConnectionState.connected(selection).navigationIntent(isRecordOnlyCapture: true),
            .openCapture
        )
    }

    func testConnectionStateOwnsSelectedDeviceStatusText() {
        let selection = ConnectionSelection(
            platformIdentifier: "vesc-1234",
            title: "VESC",
            route: nil, protocolFamily: .vesc
        )
        let failure = SessionConnectionFailure.connectFailed("timed out")

        XCTAssertEqual(
            ConnectionState.connecting(selection, phase: .discoveringServices).statusText,
            SessionConnectionPhase.discoveringServices.displayText
        )
        XCTAssertEqual(
            ConnectionState.retrying(
                selection,
                retry: SessionConnectionRetry(
                    platformIdentifier: selection.platformIdentifier,
                    attempt: 1,
                    deadline: MonotonicMilliseconds(0),
                    failure: failure
                )
            ).statusText,
            localizedAppText("picker.status.retrying")
        )
        XCTAssertEqual(
            ConnectionState.connected(selection).statusText,
            SessionConnectionPhase.live.displayText
        )
        XCTAssertEqual(
            ConnectionState.failed(selection, failure).statusText,
            SessionConnectionPhase.failed(failure).displayText
        )
        XCTAssertNil(ConnectionState.picker.statusText)
    }

    @MainActor
    func testOwnsPersistedVehicleNames() throws {
        let suiteName = "DevicePresentationModelTests.deviceNames.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let selectionStore = DevicePickerSelectionStore(defaults: defaults)
        selectionStore.save(platformIdentifier: "wheel-1", displayName: "Saved wheel")
        let model = makeFixture(selectedDeviceStore: selectionStore)

        XCTAssertEqual(model.rideMapVehicleIdentity, "wheel-1")
        XCTAssertEqual(model.rideMapVehicleName, "Saved wheel")

        model.rememberVehicleName("NF2557", for: "wheel-1")
        XCTAssertEqual(model.rideMapVehicleName, "NF2557")
    }

    @MainActor
    func testRideMapIdentityUsesRustSelectedIdentifier() throws {
        let suiteName = "DevicePresentationModelTests.selectedLinkIdentity.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        store.save(platformIdentifier: "saved-wheel")
        let model = makeFixture(selectedDeviceStore: store)

        XCTAssertEqual(model.rideMapVehicleIdentity, "saved-wheel")

        model.renderFixture(
            ConnectionSelection(platformIdentifier: "active-wheel", title: "Active wheel", route: nil))
        XCTAssertEqual(model.rideMapVehicleIdentity, "active-wheel")

        model.clearSelection()
        XCTAssertEqual(model.rideMapVehicleIdentity, "saved-wheel")
    }

    @MainActor
    func testGarageActionStateUsesRustLinkProjection() {
        let model = makeFixture()
        let identifier = "active-wheel"
        model.renderFixture(ConnectionSelection(platformIdentifier: identifier, title: "Active wheel", route: nil))

        XCTAssertEqual(model.garageActionState(for: identifier.uppercased()), .connected)
        XCTAssertEqual(model.garageActionState(for: "saved-wheel"), .saved)

        model.fixture.stage = .failed
        model.refreshLink()
        XCTAssertEqual(model.garageActionState(for: identifier), .retry)
        XCTAssertEqual(model.garageActionState(for: "saved-wheel"), .connect)
    }

    @MainActor
    func testFailedLinkWithoutDiagnosticDoesNotInventScanFailureText() {
        let model = makeFixture()
        let row = DevicePickerRow(
            id: "nearby-wheel", title: "Nearby wheel", subtitle: "", detail: "",
            state: .supported(action: "Connect"), symbolName: "circle")
        let scan = DevicePickerScanState(status: .scanning, rows: [row])
        model.fixture.scanState = scan
        model.fixture.stage = .failed
        model.refreshLink()

        XCTAssertEqual(model.scanState?.status, scan.status)
        XCTAssertEqual(model.scanState?.rows.map(\.id), [row.id])
    }

    @MainActor
    func testCommitsPairSelectionOnlyAfterAcceptedAction() throws {
        let suiteName = "DevicePresentationModelTests.devicePair.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let model = makeFixture(selectedDeviceStore: store)
        let row = DevicePickerRow(
            id: "wheel-1",
            title: "Saved wheel",
            subtitle: "Electric unicycle",
            detail: "Supported device",
            state: .supported(action: "Connect"),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle
        )
        model.fixture.scanState = DevicePickerScanState(status: .scanning, rows: [row])

        let refused = model.pair(
            platformIdentifier: row.id
        ) { _ in false }
        guard case .refused = refused else {
            return XCTFail("expected a refused pair action")
        }
        XCTAssertNil(store.platformIdentifier)
        XCTAssertEqual(model.connectionState, .picker)

        let accepted = model.pair(
            platformIdentifier: row.id
        ) { $0 == row }
        guard case .accepted(let acceptedRow) = accepted else {
            return XCTFail("expected the selected row to be accepted")
        }
        XCTAssertEqual(acceptedRow, row)
        XCTAssertEqual(store.platformIdentifier, row.id)
        XCTAssertEqual(store.displayName(for: row.id), row.title)
        XCTAssertTrue(model.hasSavedDevice)
    }

    @MainActor
    func testProtocolIdentityUpdatesRouteWithoutReplacingSelectedTitle() {
        let model = makeFixture()
        let selection = ConnectionSelection(
            platformIdentifier: "vesc-1",
            title: "Little FOCer BT",
            route: .electricUnicycle
        )
        model.renderFixture(selection)
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "vesc-1",
            displayName: "VESC stream",
            productCategory: "VESC Onewheel",
            evidence: "protocol reply",
            detail: "VESC device",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: "circle.hexagongrid.circle",
            protocolFamily: .vesc
        )

        model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: true)

        XCTAssertEqual(model.selectedRideTitle, "Little FOCer BT")
        XCTAssertNil(model.selectedConnectionRoute)
        XCTAssertEqual(model.selectedProtocolFamily, .vesc)
    }

    @MainActor
    func testProtocolIdentityCannotReplaceAnotherSelectedDevice() {
        let model = makeFixture()
        let selection = ConnectionSelection(
            platformIdentifier: "wheel-2",
            title: "Selected wheel",
            route: .electricUnicycle
        )
        model.renderFixture(selection)
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "wheel-1",
            displayName: "Other wheel",
            productCategory: "Electric unicycle",
            evidence: "protocol reply",
            detail: "Other device",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: "circle.hexagongrid.circle",
            protocolFamily: .vesc
        )

        model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: true)

        XCTAssertEqual(model.selectedRideIdentifier, "wheel-2")
        XCTAssertEqual(model.selectedRideTitle, "Selected wheel")
        XCTAssertEqual(model.selectedConnectionRoute, .electricUnicycle)
    }

    @MainActor
    func testProtocolIdentityCannotPersistNamesForAnotherSelectedDevice() throws {
        let suiteName = "DevicePresentationModelTests.protocolName.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let model = makeFixture(selectedDeviceStore: store)
        model.renderFixture(
            ConnectionSelection(
                platformIdentifier: "current-wheel",
                title: "Current wheel",
                route: .electricUnicycle
            )
        )
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "older-core-bluetooth-id",
            displayName: "NF2557",
            productCategory: "Electric unicycle",
            evidence: "protocol reply",
            detail: "resolved device",
            support: .supported(connectionRoute: .electricUnicycle, electricUnicycleModel: .aero),
            symbolName: "circle.hexagongrid.circle"
        )

        model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: true)

        XCTAssertNil(store.displayName(for: candidate.platformIdentifier))
        XCTAssertNil(model.persistedVehicleName(for: candidate.platformIdentifier))
        XCTAssertEqual(model.selectedRideIdentifier, "current-wheel")
        XCTAssertEqual(model.selectedRideTitle, "Current wheel")
    }

    @MainActor
    func testRecordOnlyCaptureDoesNotPersistProtocolIdentityCandidate() throws {
        let suiteName = "DevicePresentationModelTests.recordOnlyProtocolName.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let model = makeFixture(selectedDeviceStore: store)
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "wheel-1",
            displayName: "NF2557",
            productCategory: "Electric unicycle",
            evidence: "protocol reply",
            detail: "resolved device",
            support: .supported(connectionRoute: .electricUnicycle, electricUnicycleModel: .aero),
            symbolName: "circle.hexagongrid.circle"
        )

        model.fixture.protocolIdentityCandidate = candidate
        model.applyProtocolIdentityCandidate(candidate, allowsRidePresentation: false)

        XCTAssertEqual(model.protocolIdentityCandidate, candidate)
        XCTAssertNil(store.displayName(for: candidate.platformIdentifier))
        XCTAssertNil(model.selectedRideIdentifier)
    }

    @MainActor
    func testMeaningfulDeviceNameRejectsAnIdentityAsItsOwnDisplayName() {
        XCTAssertNil(DevicePresentationModel.meaningfulDeviceName("wheel-1", identity: "wheel-1"))
        XCTAssertNil(DevicePresentationModel.meaningfulDeviceName("", identity: "wheel-1"))
        XCTAssertEqual(
            DevicePresentationModel.meaningfulDeviceName("NF2557", identity: "wheel-1"),
            "NF2557"
        )
    }

    @MainActor
    func testConnectionSelectionAcceptsCatalogCandidateWithoutLegacyRoute() throws {
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: "fiido-1",
            displayName: "Fiido",
            productCategory: "Electric bicycle",
            evidence: "protocol reply",
            detail: "Catalog protocol",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: "bicycle",
            protocolFamily: .catalog
        )
        let selection = try XCTUnwrap(DevicePresentationModel.connectionSelection(from: candidate))
        XCTAssertEqual(selection.platformIdentifier, "fiido-1")
        XCTAssertEqual(selection.protocolFamily, .catalog)
        XCTAssertNil(selection.route)
    }
}

@MainActor
final class FixtureLinkSource: DeviceLinkReading {
    let session = CutoutSessionStateHandle()
    var settings: DeviceSettings { session.settings() }
    var faultHistoryReadback: FaultHistoryReadback? { nil }
    func currentBms() -> BmsSnapshot? { nil }
    var controller: (ConnectionAttemptToken, MobileVescMotorConfigurationDto)?
    func motorConfiguration(for token: ConnectionAttemptToken) -> MobileVescMotorConfigurationDto? {
        controller?.0 == token ? controller?.1 : nil
    }
    var stage: MobileLinkStageDto?
    var snapshot: MobileDeviceSessionSnapshotDto?
    var scanState = DevicePickerScanState(status: .idle, rows: [])
    private var candidate: DevicePickerDiscoveryCandidate?
    private var selectionAtPublication: String?
    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? {
        get { selectionAtPublication == session.linkView().platformIdentifier ? candidate : nil }
        set {
            selectionAtPublication = session.linkView().platformIdentifier
            candidate = newValue
        }
    }
    func currentLink() -> MobileLinkViewDto {
        var view = session.linkView()
        if let stage { view.stage = stage }
        if let snapshot { view.session = snapshot }
        return view
    }
}

@MainActor
private func makeFixture(selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore())
    -> DevicePresentationModel
{
    let fixture = FixtureLinkSource()
    return DevicePresentationModel(session: fixture.session, source: fixture, selectedDeviceStore: selectedDeviceStore)
}

@MainActor
extension DevicePresentationModel {
    fileprivate var fixture: FixtureLinkSource { source as! FixtureLinkSource }

    fileprivate func renderSessionFixture(_ snapshot: MobileDeviceSessionSnapshotDto?) {
        fixture.snapshot = snapshot
        refreshLink()
    }

    fileprivate func renderFixture(_ selection: ConnectionSelection, stage: MobileLinkStageDto = .live) {
        _ = fixture.session.observeLink(
            event: .identify(identifier: selection.platformIdentifier),
            label: selection.linkLabel, diagnostic: nil)
        fixture.stage = stage
        refreshLink()
    }
}
