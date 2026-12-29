import CutoutMobileFFI
import Observation
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

final class CutoutAppRouteTests: XCTestCase {
    @MainActor
    func testVehicleKindSaveCompletionPreservesAReopenedSheetOnTheSameAttempt() throws {
        let token = try XCTUnwrap(
            CutoutSessionStateHandle().beginConnectionAttempt(platformIdentifier: "controller", nowMs: 0).token)
        let original = DeviceTuneRouteView.VehicleKindChoice(token: token, kind: .eskate)
        let replacement = DeviceTuneRouteView.VehicleKindChoice(token: token, kind: .ebike)
        XCTAssertNotEqual(original.id, replacement.id)
        var current: DeviceTuneRouteView.VehicleKindChoice? = replacement
        original.dismiss(from: &current)
        XCTAssertEqual(current?.id, replacement.id)
        replacement.dismiss(from: &current)
        XCTAssertNil(current)
    }

    func testScreenRoutesMatchTopLevelSections() {
        XCTAssertEqual(CutoutAppRoute.route(for: .eucRide), .eucRide)
        XCTAssertEqual(CutoutAppRoute.route(for: .vescRide), .vescRide)
        XCTAssertEqual(CutoutAppRoute.route(for: .bmsOverview), .eucPack(.bmsOverview))
        XCTAssertEqual(CutoutAppRoute.route(for: .bmsCellMap), .eucPack(.bmsCellMap))
        XCTAssertEqual(CutoutAppRoute.route(for: .bmsCellDetail), .eucPack(.bmsCellDetail(nil)))
        XCTAssertEqual(CutoutAppRoute.route(for: .bmsUnknownTopology), .eucPack(.bmsUnknownTopology))
        XCTAssertEqual(CutoutAppRoute.route(for: .bmsNoData), .eucPack(.bmsNoData))
        XCTAssertEqual(CutoutAppRoute.route(for: .vescDebug), .vescDebug)
    }

    func testNavigationLabelsResolveFromTheAppCatalog() {
        XCTAssertEqual(localizedAppText("navigation.tab.cells"), "Cells")
        XCTAssertEqual(localizedAppText("lighting.power"), "Power")
        XCTAssertEqual(localizedAppText("lighting.default_name"), "Lighting accessory")
        XCTAssertEqual(localizedAppText("lighting.connection.scanning"), "Scanning")
        XCTAssertEqual(localizedAppText("lighting.choose_accessory"), "Choose accessory")
        XCTAssertEqual(localizedAppText("lighting.pairing.nearby_title"), "Nearby devices")
        XCTAssertEqual(localizedAppText("navigation.tab.faults"), "Faults")
        XCTAssertEqual(localizedAppText("picker.title"), "Choose device")
        XCTAssertEqual(localizedAppText("picker.subtitle.nearby_devices"), "Nearby Bluetooth devices")
        XCTAssertEqual(localizedAppText("bms.detail.back_to_cell_map"), "Back to cell map")
        XCTAssertEqual(localizedAppText("bms.detail.group", Int64(3)), "Group 3")
        XCTAssertEqual(localizedAppText("bms.detail.trend", "stable"), "Trend: stable")
        XCTAssertEqual(localizedAppText("bms.overview.usable_energy"), "Usable energy")
        XCTAssertEqual(localizedAppText("bms.overview.average_group"), "Average group")
        XCTAssertEqual(localizedAppText("bms.overview.lowest_group"), "Lowest group")
        XCTAssertEqual(localizedAppText("bms.overview.highest_temperature"), "Highest temperature")
        XCTAssertEqual(localizedAppText("bms.overview.balancing"), "Balancing")
        XCTAssertEqual(localizedAppText("bms.overview.fault_state"), "Fault state")
        XCTAssertEqual(localizedAppText("bms.overview.pack_telemetry"), "Pack telemetry")
        XCTAssertEqual(localizedAppText("bms.unknown.reported_voltage"), "Reported voltage")
        XCTAssertEqual(localizedAppText("bms.unknown.cell_count"), "Cell count")
        XCTAssertEqual(localizedAppText("bms.unknown.temperatures"), "Temperatures")
        XCTAssertEqual(localizedAppText("bms.unknown.fault_bits"), "Fault bits")
        XCTAssertEqual(localizedAppText("bms.unknown.next_capture_flow"), "Record Bluetooth data")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence.medium"), "Medium")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence.low"), "Low")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence.unknown"), "Unknown")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence_detail.not_cell_safe"), "Cell data unavailable")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence_detail.telemetry_unavailable"), "Telemetry unavailable")
        XCTAssertEqual(localizedAppText("bms.no_data.pack_estimate"), "PACK ESTIMATE")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence"), "CONFIDENCE")
        XCTAssertEqual(localizedAppText("bms.no_data.what_we_can_see"), "AVAILABLE DATA")
        XCTAssertEqual(localizedAppText("bms.no_data.pack_voltage"), "Pack voltage")
        XCTAssertEqual(localizedAppText("bms.no_data.ride_sag"), "Ride sag")
        XCTAssertEqual(localizedAppText("bms.no_data.load_now"), "Load now")
        XCTAssertEqual(localizedAppText("bms.no_data.what_is_unknown"), "UNAVAILABLE DATA")
        XCTAssertEqual(localizedAppText("bms.no_data.pack_estimate_accessibility"), "Pack estimate")
        XCTAssertEqual(localizedAppText("bms.no_data.confidence_accessibility"), "Confidence")
        XCTAssertEqual(
            localizedAppText("bms.no_data.estimate_detail.recent_sag"), "Based on voltage and voltage sag")
        XCTAssertEqual(localizedAppText("bms.no_data.estimate_detail.voltage_curve"), "Based on voltage")
        XCTAssertEqual(localizedAppText("bms.no_data.estimate_detail.unavailable"), "Estimate unavailable")
        XCTAssertEqual(localizedAppText("bms.diagnostics.title"), "BMS diagnostics")
        XCTAssertEqual(localizedAppText("bms.diagnostics.detail"), "Battery readings and fault codes")
        XCTAssertEqual(localizedAppText("bms.display_modes"), "Display modes")
        XCTAssertEqual(localizedAppText("picker.section.setup"), "Setup")
        XCTAssertEqual(localizedAppText("picker.advanced_capture"), "Capture unknown device")
        XCTAssertEqual(localizedAppText("picker.capture_kind.label"), "Device kind for capture")
        XCTAssertEqual(localizedAppText("picker.capture_kind.placeholder"), "Device model")
        XCTAssertEqual(
            localizedAppText("picker.capture_kind.hint"),
            "Enter the device family and model, for example EUC NOSFET Aeon")
        XCTAssertEqual(localizedAppText("picker.section.supported_now"), "Supported now")
        XCTAssertEqual(localizedAppText("picker.section.detected_devices"), "Detected devices")
        XCTAssertEqual(localizedAppText("picker.section.record_only"), "Record only")
        XCTAssertEqual(
            localizedAppText("picker.capture_kind_required_hint"), "Enter a device kind above to enable capture")
        XCTAssertEqual(localizedAppText("capture.stop"), "Stop & Save")
        XCTAssertEqual(localizedAppText("picker.use_action.hint"), "Connect to this device")
        XCTAssertEqual(localizedAppText("picker.error.device_no_longer_available"), "Device is no longer available")
        XCTAssertEqual(localizedAppText("app.command.no_connected_device"), "No connected device")
        XCTAssertEqual(localizedAppText("app.command.disconnect"), "Disconnect")
        XCTAssertEqual(localizedAppText("app.command.navigate"), "Navigate")
        XCTAssertEqual(localizedAppText("navigation.section.tune"), "Tune")
        XCTAssertEqual(localizedAppText("settings.lights.title"), "Lights")
        XCTAssertEqual(localizedAppText("settings.headlight.title"), "Headlight")
        XCTAssertEqual(localizedAppText("settings.high_beam.title"), "High beam")
        XCTAssertEqual(localizedAppText("settings.capabilities.title"), "Other settings")
        XCTAssertEqual(localizedAppText("settings.capabilities.unverified"), "Needs validation")
        XCTAssertEqual(localizedAppText("settings.capabilities.unsupported"), "Not supported")
        XCTAssertEqual(localizedAppText("settings.state.pending"), "Pending")
        XCTAssertEqual(localizedAppText("settings.state.confirmed"), "Confirmed")
        XCTAssertEqual(localizedAppText("settings.state.confirmed_ago", Int64(2)), "Confirmed 2s ago")
        XCTAssertEqual(localizedAppText("settings.state.refused"), "Refused")
        XCTAssertEqual(localizedAppText("settings.state.failed"), "Failed")
        XCTAssertEqual(localizedAppText("settings.transport.cancelled"), "Cancelled")
        XCTAssertEqual(localizedAppText("settings.pedal_mode.title"), "Pedal mode")
        XCTAssertEqual(localizedAppText("settings.roll_angle.title"), "Roll angle")
        XCTAssertEqual(localizedAppText("settings.roll_angle.footer"), "Change only while parked.")
        XCTAssertEqual(localizedAppText("settings.roll_angle.high"), "High")
        XCTAssertEqual(localizedAppText("settings.acceleration_assist.title"), "Acceleration assist")
        XCTAssertEqual(localizedAppText("settings.taillight.title"), "Taillight")
        XCTAssertEqual(
            localizedAppText("settings.headlight.help"),
            "Requests are submitted immediately to the connected wheel."
        )
        XCTAssertEqual(
            localizedAppText("camera.connection.bluetooth_warning"),
            "Camera Wi-Fi may interrupt Bluetooth audio."
        )
        XCTAssertEqual(
            localizedAppText("camera.command.timed_out"),
            "Camera request timed out; result is unknown."
        )
        XCTAssertEqual(
            localizedAppText("camera.error.unsupported_profile"),
            "Unsupported camera firmware."
        )
        XCTAssertEqual(
            localizedAppText("camera.error.origin_mismatch"),
            "The camera connection changed. Reconnect to the camera’s Wi-Fi and retry."
        )
        XCTAssertEqual(localizedAppText("camera.preview.export"), "Export preview")
        XCTAssertEqual(
            localizedAppText("bms.no_data.pack_estimate_accessibility_value", "71", "Based on voltage"),
            "71%. Based on voltage"
        )
        XCTAssertEqual(
            localizedAppText("bms.no_data.confidence_accessibility_value", "Medium", "Cell data unavailable"),
            "Medium. Cell data unavailable"
        )
        XCTAssertEqual(
            PevScreen(id: .bmsCellDetail, title: "", subtitle: "", secondaryValue: "").tabTitle,
            "Cells"
        )
        XCTAssertEqual(
            PevScreen(id: .bmsUnknownTopology, title: "", subtitle: "", secondaryValue: "").tabTitle,
            "Faults"
        )
    }

    func testLightingPresetSavingRequiresRequestedSettingsAndIdentity() {
        XCTAssertTrue(
            lightingPresetSaveEligibility(
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
                commandStatus: .confirmed
            )
        )
        XCTAssertFalse(
            lightingPresetSaveEligibility(
                platformIdentifier: nil,
                commandStatus: .confirmed
            )
        )
        XCTAssertTrue(
            lightingPresetSaveEligibility(
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
                commandStatus: .requested
            )
        )
        XCTAssertFalse(
            lightingPresetSaveEligibility(
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
                commandStatus: .idle
            )
        )
    }

    func testLightingNavigationSurvivesWheelLossAndKeepsMapDeviceFamily() {
        XCTAssertTrue(CutoutAppRoute.lighting(.euc).preservesNavigationOnConnectionLoss)
        XCTAssertTrue(CutoutAppRoute.lighting(.vesc).preservesNavigationOnConnectionLoss)
        XCTAssertEqual(
            CutoutAppRoute.rideMap.destination(
                forNavigationTarget: .lighting, connectionRoute: nil, protocolFamily: .vesc),
            .lighting(.vesc)
        )
    }

    func testLightingAutoStartRequiresRememberedIdentity() {
        XCTAssertTrue(shouldAutoStartLightingSession(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        XCTAssertFalse(shouldAutoStartLightingSession(platformIdentifier: nil))
        XCTAssertFalse(shouldAutoStartLightingSession(platformIdentifier: ""))
        XCTAssertFalse(shouldAutoStartLightingSession(platformIdentifier: "legacy-melk"))
    }

    func testLightingColorSelectionKeepsPrimaryAndNeutralColorsStable() {
        let red = lightingColorSelection(red: 255, green: 0, blue: 0)
        XCTAssertEqual(red.hue, 0, accuracy: 0.0001)
        XCTAssertEqual(red.saturation, 1, accuracy: 0.0001)

        let cyan = lightingColorSelection(red: 0, green: 255, blue: 255)
        XCTAssertEqual(cyan.hue, 0.5, accuracy: 0.0001)
        XCTAssertEqual(cyan.saturation, 1, accuracy: 0.0001)

        let white = lightingColorSelection(red: 255, green: 255, blue: 255)
        XCTAssertEqual(white.hue, 0, accuracy: 0.0001)
        XCTAssertEqual(white.saturation, 0, accuracy: 0.0001)
    }

    func testEucPackRouteRejectsNonPackScreens() {
        XCTAssertNil(EucPackScreen(screenID: .vescRide))
        XCTAssertNil(EucPackScreen(screenID: .vescDebug))
        XCTAssertEqual(EucPackScreen(screenID: .bmsOverview), .bmsOverview)
    }

    func testRouteFocusIdentityDistinguishesEveryDestination() {
        let routes: Set<CutoutAppRoute> = [
            .devicePicker,
            .nearbyScan,
            .eucRide,
            .tune,
            .eucPack(.bmsOverview),
            .eucPack(.bmsCellMap),
            .eucPack(.bmsCellDetail(nil)),
            .eucPack(.bmsUnknownTopology),
            .eucPack(.bmsNoData),
            .eucPack(.root),
            .vescRide,
            .vescDebug,
            .capture,
            .camera,
            .garageVehicle(platformIdentifier: "wheel-a"),
        ]

        XCTAssertEqual(routes.count, 15)
    }

    func testBmsDetailRouteStaysSelectedOnlyWhileItsGroupExists() {
        XCTAssertTrue(EucPackScreen.bmsCellDetail(4).hasAvailableSelectedGroup(in: [1, 4, 7]))
        XCTAssertFalse(EucPackScreen.bmsCellDetail(4).hasAvailableSelectedGroup(in: [1, 7]))
        XCTAssertTrue(EucPackScreen.bmsCellDetail(4).hasAvailableSelectedGroup(in: nil))
        XCTAssertTrue(EucPackScreen.bmsCellDetail(nil).hasAvailableSelectedGroup(in: [1, 7]))
        XCTAssertTrue(EucPackScreen.bmsOverview.hasAvailableSelectedGroup(in: [1, 7]))
    }

    func testConnectionRoutesMatchRideSections() {
        XCTAssertEqual(CutoutAppRoute.route(for: DevicePickerConnectionRoute.electricUnicycle), .eucRide)
        XCTAssertEqual(CutoutAppRoute.route(for: DevicePickerConnectionRoute.onewheel), .vescRide)
        XCTAssertEqual(CutoutAppRoute.route(for: DevicePickerConnectionRoute.eskate), .vescRide)
        XCTAssertEqual(CutoutAppRoute.route(for: DevicePickerConnectionRoute.scooter), .vescRide)
        XCTAssertEqual(CutoutAppRoute.route(for: nil), .devicePicker)
        XCTAssertEqual(CutoutAppRoute.rideShell(for: nil), .vescRide)
        XCTAssertEqual(CutoutAppRoute.rideShell(for: .electricUnicycle), .eucRide)
    }

    func testConnectedPathProjectionRecoversRideAfterNavigationRaces() {
        let connected = ConnectionState.connected(
            ConnectionSelection(
                platformIdentifier: "refloat-1",
                title: "Onewheel",
                route: nil,
                protocolFamily: .vesc
            )
        )

        for stalePath: [CutoutAppRoute] in [[], [.nearbyScan]] {
            XCTAssertEqual(
                CutoutAppRoute.projectedNavigationPath(
                    from: stalePath,
                    connectionState: connected,
                    isRecordOnlyCapture: false
                ),
                [.vescRide],
                "A connected picker or top-level scan path should resolve to the active Ride."
            )
        }

        let resetAfterConnect = CutoutAppRoute.projectedNavigationPath(
            from: [], connectionState: connected, isRecordOnlyCapture: false)
        XCTAssertEqual(
            CutoutAppRoute.projectedNavigationPath(
                from: resetAfterConnect,
                connectionState: connected,
                isRecordOnlyCapture: false
            ),
            [.vescRide]
        )
        XCTAssertEqual(
            CutoutAppRoute.vescRide.primaryNavigationTabs(
                for: connected.connectedSelection?.route,
                protocolFamily: connected.connectedSelection?.protocolFamily
            ).map(\.id),
            [.ride, .map, .tune, .more]
        )
        for garagePath: [CutoutAppRoute] in [
            [.garage], [.more, .garage], [.more, .garage, .garageVehicle(platformIdentifier: "refloat-1")],
            [.more, .garage, .nearbyScan],
        ] {
            XCTAssertEqual(
                CutoutAppRoute.projectedNavigationPath(
                    from: garagePath,
                    connectionState: connected,
                    isRecordOnlyCapture: false
                ),
                garagePath,
                "Garage browsing and Find another vehicle remain available after connecting."
            )
        }
    }

    func testConnectionProjectionKeepsIndependentMapMoreAndManualCaptureRoutes() {
        let connected = ConnectionState.connected(
            ConnectionSelection(
                platformIdentifier: "refloat-1",
                title: "Onewheel",
                route: nil,
                protocolFamily: .vesc
            )
        )
        let independentPaths: [[CutoutAppRoute]] = [
            [.rideMap],
            [.rideMap, .rideMapDetail(rideID: "ride-1")],
            [.more],
            [.more, .camera],
            [.capture],
        ]
        for path in independentPaths {
            XCTAssertEqual(
                CutoutAppRoute.projectedNavigationPath(
                    from: path,
                    connectionState: connected,
                    isRecordOnlyCapture: false
                ),
                path
            )
        }

        XCTAssertEqual(
            CutoutAppRoute.projectedNavigationPath(
                from: [.rideMap],
                connectionState: connected,
                isRecordOnlyCapture: true
            ),
            [.rideMap]
        )
        XCTAssertEqual(
            CutoutAppRoute.projectedNavigationPath(
                from: [],
                connectionState: connected,
                isRecordOnlyCapture: true
            ),
            [.capture]
        )
    }

    func testGarageConnectMovesThroughPickerBeforeLiveRideProjection() {
        let selection = ConnectionSelection(
            platformIdentifier: "refloat-1",
            title: "Onewheel",
            route: nil,
            protocolFamily: .vesc
        )
        let connecting = ConnectionState.connecting(selection, phase: .discoveringServices)
        let garagePath: [CutoutAppRoute] = [.more, .garage]
        XCTAssertEqual(
            CutoutAppRoute.projectedNavigationPath(
                from: garagePath,
                connectionState: connecting,
                isRecordOnlyCapture: false
            ),
            garagePath
        )

        let pickerPath = CutoutAppRoute.projectedNavigationPath(
            from: CutoutAppRoute.navigationPath(for: .devicePicker),
            connectionState: connecting,
            isRecordOnlyCapture: false
        )
        XCTAssertEqual(pickerPath, [])
        XCTAssertEqual(
            CutoutAppRoute.projectedNavigationPath(
                from: pickerPath,
                connectionState: .connected(selection),
                isRecordOnlyCapture: false
            ),
            [.vescRide]
        )
    }

    func testDisconnectProjectionReturnsRideToPickerAndKeepsStandaloneRoutes() {
        for ride in [CutoutAppRoute.eucRide, .vescRide] {
            XCTAssertEqual(
                CutoutAppRoute.projectedNavigationPath(
                    from: [ride], connectionState: .picker, isRecordOnlyCapture: false),
                []
            )
        }
        for path: [CutoutAppRoute] in [[.rideMap], [.more], [.more, .garage], [.capture]] {
            XCTAssertEqual(
                CutoutAppRoute.projectedNavigationPath(
                    from: path, connectionState: .picker, isRecordOnlyCapture: false),
                path
            )
        }
    }

    func testNavigationPathKeepsPickerAtRootAndReplacesConnectedDestinations() {
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .devicePicker), [])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .eucRide), [.eucRide])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .tune), [.tune])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .eucPack(.bmsOverview)), [.tune, .eucPack(.bmsOverview)])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .vescDebug), [.tune, .vescDebug])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .capture), [.capture])
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: .camera), [.more, .camera])
    }

    func testNavigationPathNestsRideMapDetailUnderMap() {
        XCTAssertEqual(
            CutoutAppRoute.navigationPath(for: .rideMapDetail(rideID: "ride-1")),
            [.rideMap, .rideMapDetail(rideID: "ride-1")]
        )
    }

    func testNearbyScanNestsUnderDevicePickerAndPopsBackCleanly() {
        let path = CutoutAppRoute.navigationPath(for: .nearbyScan)
        XCTAssertEqual(path, [.nearbyScan])
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: path), .devicePicker)
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: path, root: .devicePicker), [.nearbyScan])
        XCTAssertTrue(CutoutAppRoute.nearbyScan.preservesNavigationOnConnectionLoss)
        XCTAssertFalse(CutoutAppRoute.nearbyScan.isMoreDestination)
        XCTAssertEqual(
            CutoutAppRoute.nearbyScan.primaryNavigationTabs(for: nil).filter(\.isSelected).map(\.id),
            [.devices]
        )

        var backFromDevices = path
        backFromDevices.removeLast()
        XCTAssertEqual(backFromDevices, [])
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: backFromDevices), .devicePicker)

        let fromGarage: [CutoutAppRoute] = [.more, .garage, .nearbyScan]
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: fromGarage), .more)
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: fromGarage, root: .more), [.garage, .nearbyScan])
        var poppedFromGarage = fromGarage
        poppedFromGarage.removeLast()
        XCTAssertEqual(poppedFromGarage, [.more, .garage])
    }

    func testGaragePushingNearbyScanAndVehicleDetailKeepsTopAndPopsBack() {
        var fromDevices: [CutoutAppRoute] = [.garage]
        fromDevices.append(.nearbyScan)
        XCTAssertEqual(fromDevices.last, .nearbyScan)
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: fromDevices), .devicePicker)
        XCTAssertEqual(
            CutoutAppRoute.stackNavigationPath(for: fromDevices, root: .devicePicker), [.garage, .nearbyScan])
        fromDevices.removeLast()
        XCTAssertEqual(fromDevices, [.garage])

        var fromMore: [CutoutAppRoute] = [.more, .garage]
        fromMore.append(.nearbyScan)
        XCTAssertEqual(fromMore.last, .nearbyScan)
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: fromMore), .more)
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: fromMore, root: .more), [.garage, .nearbyScan])
        fromMore.removeLast()
        XCTAssertEqual(fromMore, [.more, .garage])

        let detail = CutoutAppRoute.garageVehicle(platformIdentifier: "wheel-a")
        XCTAssertEqual(CutoutAppRoute.navigationPath(for: detail), [.more, .garage, detail])
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: CutoutAppRoute.navigationPath(for: detail)), .more)
        XCTAssertTrue(detail.preservesNavigationOnConnectionLoss)
        XCTAssertTrue(detail.isMoreDestination)

        var detailFromMore: [CutoutAppRoute] = [.more, .garage]
        detailFromMore.append(detail)
        XCTAssertEqual(detailFromMore.last, detail)
        detailFromMore.removeLast()
        XCTAssertEqual(detailFromMore, [.more, .garage])
    }

    func testCameraKeepsRideAndMapTabsWithMoreSelectedForBothDeviceFamilies() throws {
        for connectionRoute in [DevicePickerConnectionRoute.electricUnicycle, .onewheel, .eskate, .scooter] {
            let cameraTabs = CutoutAppRoute.camera.primaryNavigationTabs(for: connectionRoute)
            XCTAssertEqual(
                cameraTabs.map(\.id),
                [.ride, .map, .tune, .more]
            )
            XCTAssertEqual(cameraTabs.filter(\.isSelected).map(\.id), [.more])
            let rideTab = try XCTUnwrap(cameraTabs.first(where: { $0.id == .ride }))
            let rideRoute = CutoutAppRoute.route(for: connectionRoute)
            XCTAssertEqual(CutoutAppRoute.camera.destination(for: rideTab, connectionRoute: connectionRoute), rideRoute)
            let cameraTab = try XCTUnwrap(
                CutoutAppRoute.more.moreNavigationTabs(for: connectionRoute).first(where: {
                    $0.id == .camera
                }))
            XCTAssertEqual(rideRoute.destination(for: cameraTab, connectionRoute: connectionRoute), .camera)
            let mapTab = try XCTUnwrap(cameraTabs.first(where: { $0.id == .map }))
            XCTAssertEqual(CutoutAppRoute.camera.destination(for: mapTab, connectionRoute: connectionRoute), .rideMap)
            let moreTab = try XCTUnwrap(cameraTabs.first(where: { $0.id == .more }))
            XCTAssertEqual(CutoutAppRoute.camera.destination(for: moreTab, connectionRoute: connectionRoute), .camera)
        }
    }

    func testCameraTabWorksWithoutARideConnectionAndReturnsToDevices() throws {
        let tabs = CutoutAppRoute.camera.primaryNavigationTabs(for: nil)
        XCTAssertEqual(tabs.map(\.id), [.devices, .map, .more])
        XCTAssertEqual(tabs.filter(\.isSelected).map(\.id), [.more])
        let devices = try XCTUnwrap(tabs.first(where: { $0.id == .devices }))
        XCTAssertEqual(CutoutAppRoute.camera.destination(for: devices), .devicePicker)
        let camera = try XCTUnwrap(
            CutoutAppRoute.more.moreNavigationTabs(for: nil).first(where: {
                $0.id == .camera
            }))
        XCTAssertEqual(CutoutAppRoute.devicePicker.destination(for: camera), .camera)
        XCTAssertEqual(
            CutoutAppRoute.devicePicker.primaryNavigationTabs(for: nil).filter(\.isSelected).map(\.id), [.devices])
    }

    func testRouteOwnsTheSameTabsUsedByWindowCommandsAndContent() throws {
        XCTAssertEqual(
            CutoutAppRoute.devicePicker.navigationTabs(for: nil).map(\.id), [.devices, .map, .camera, .lighting])
        XCTAssertTrue(CutoutAppRoute.capture.navigationTabs(for: nil).isEmpty)
        XCTAssertEqual(
            CutoutAppRoute.eucRide.navigationTabs(for: .electricUnicycle).map(\.id),
            [.ride, .lighting, .camera, .map, .tune]
        )
        XCTAssertEqual(
            CutoutAppRoute.vescRide.navigationTabs(for: nil, protocolFamily: .vesc).map(\.id),
            [.ride, .lighting, .camera, .map, .tune, .logs]
        )
        let vescTabs = CutoutAppRoute.vescRide.availableNavigationTabs(for: nil, protocolFamily: .vesc)
        let tuneTab = try XCTUnwrap(vescTabs.first(where: { $0.id == .tune }))
        XCTAssertEqual(
            CutoutAppRoute.vescRide.destination(for: tuneTab, connectionRoute: nil, protocolFamily: .vesc), .tune)
        XCTAssertTrue(
            CutoutAppRoute.eucPack(.bmsOverview)
                .navigationTabs(for: .electricUnicycle)
                .first(where: { $0.id == .tune })?.isSelected == true
        )
        XCTAssertTrue(
            CutoutAppRoute.eucPack(.root)
                .navigationTabs(for: .electricUnicycle)
                .first(where: { $0.id == .tune })?.isSelected == true
        )
        XCTAssertTrue(
            CutoutAppRoute.vescDebug
                .navigationTabs(for: nil, protocolFamily: .vesc)
                .first(where: { $0.id == .tune })?.isSelected == true
        )
        XCTAssertEqual(
            CutoutAppRoute.tune.navigationTabs(for: .electricUnicycle).filter(\.isSelected).map(\.id),
            [.tune]
        )
        XCTAssertEqual(
            CutoutAppRoute.tune.navigationTabs(for: nil, protocolFamily: .vesc).filter(\.isSelected).map(\.id),
            [.tune]
        )
        XCTAssertEqual(CutoutAppRoute.route(forNavigationTarget: .vescRide), .vescRide)
        XCTAssertEqual(CutoutAppRoute.route(forNavigationTarget: .screen(.bmsOverview)), .eucPack(.bmsOverview))
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .ride), "1")
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .pack), "2")
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .map), "3")
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .tune), "4")
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .debug), "5")
        XCTAssertEqual(CutoutNavigationCommands.shortcut(for: .logs), "6")
    }

    func testNativeNavigationOmitsUnavailableDestinations() {
        XCTAssertEqual(
            CutoutAppRoute.eucRide.primaryNavigationTabs(for: .electricUnicycle).map(\.id),
            [.ride, .map, .tune, .more]
        )
        XCTAssertEqual(
            CutoutAppRoute.eucPack(.bmsOverview).primaryNavigationTabs(for: .electricUnicycle).map(\.id),
            [.ride, .map, .tune, .more]
        )
        XCTAssertEqual(
            CutoutAppRoute.vescRide.primaryNavigationTabs(for: nil, protocolFamily: .vesc).map(\.id),
            [.ride, .map, .tune, .more]
        )
        XCTAssertEqual(
            CutoutAppRoute.vescDebug.primaryNavigationTabs(for: nil, protocolFamily: .vesc).map(\.id),
            [.ride, .map, .tune, .more]
        )
        XCTAssertEqual(CutoutAppRoute.devicePicker.primaryNavigationTabs(for: nil).map(\.id), [.devices, .map, .more])
        XCTAssertTrue(CutoutAppRoute.capture.availableNavigationTabs(for: nil).isEmpty)
        XCTAssertEqual(CutoutAppRoute.camera.primaryNavigationTabs(for: nil).map(\.id), [.devices, .map, .more])
        XCTAssertEqual(
            CutoutAppRoute.more.moreNavigationTabs(for: .electricUnicycle).map(\.id),
            [.lighting, .camera]
        )
        XCTAssertEqual(
            CutoutAppRoute.more.moreNavigationTabs(for: nil, protocolFamily: .vesc).map(\.id),
            [.lighting, .camera]
        )
        XCTAssertEqual(CutoutAppRoute.more.moreNavigationTabs(for: nil).map(\.id), [.camera, .lighting])
        XCTAssertEqual(
            CutoutAppRoute.tune.primaryNavigationTabs(for: .electricUnicycle).filter(\.isSelected).map(\.id), [.tune]
        )
        XCTAssertFalse(CutoutAppRoute.tune.isMoreDestination)
    }

    func testDisconnectedMapKeepsMapCommandAvailable() {
        let tabs = CutoutAppRoute.rideMap.availableNavigationTabs(for: nil)

        XCTAssertEqual(tabs.map(\.id), [.devices, .map, .camera, .lighting])
        XCTAssertEqual(tabs.filter(\.isSelected).map(\.id), [.map])
        XCTAssertEqual(tabs.first(where: { $0.id == .map })?.destinationTarget, .rideMap)
    }

    func testHomeAndMapKeepTheSameTabsAcrossConnectionLoss() throws {
        for route in [CutoutAppRoute.devicePicker, .rideMap, .more, .camera, .lighting(.euc)] {
            let tabs = route.primaryNavigationTabs(for: nil)
            XCTAssertEqual(tabs.map(\.id), [.devices, .map, .more])
            XCTAssertEqual(tabs.filter(\.isSelected).count, 1)
            let map = try XCTUnwrap(tabs.first(where: { $0.id == .map }))
            XCTAssertEqual(route.destination(for: map), .rideMap)
            let devices = try XCTUnwrap(tabs.first(where: { $0.id == .devices }))
            XCTAssertEqual(route.destination(for: devices), .devicePicker)
        }
    }

    func testPrimaryTabChangesNeverPushANavigationDestination() {
        for route in [
            CutoutAppRoute.devicePicker, .rideMap, .more, .devicePicker, .rideMap, .eucRide, .tune, .vescRide,
        ] {
            XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: CutoutAppRoute.navigationPath(for: route)), [])
        }
    }

    func testOnlyDetailsAndMoreDestinationsPush() {
        XCTAssertEqual(
            CutoutAppRoute.stackNavigationPath(for: CutoutAppRoute.navigationPath(for: .rideMapDetail(rideID: "ride"))),
            [.rideMapDetail(rideID: "ride")]
        )
        for route in [CutoutAppRoute.camera, .lighting(.euc), .eucPack(.root), .vescDebug] {
            XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: CutoutAppRoute.navigationPath(for: route)), [route])
        }
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: [.capture]), [.capture])
    }

    func testPoppingDetailsPreservesTheSelectedPrimaryTab() {
        let detail = CutoutAppRoute.navigationPath(for: .rideMapDetail(rideID: "ride"))
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: detail), .rideMap)
        XCTAssertEqual(CutoutAppRoute.replacingStackNavigationPath([], in: detail), [.rideMap])
        let camera = CutoutAppRoute.navigationPath(for: .camera)
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: camera), .more)
        XCTAssertEqual(CutoutAppRoute.replacingStackNavigationPath([], in: camera), [.more])
        XCTAssertEqual(CutoutAppRoute.replacingStackNavigationPath([], in: [.capture]), [])
    }

    func testInactiveTabStacksCannotShowOrReplaceActiveChildren() {
        let camera: [CutoutAppRoute] = [.more, .camera]
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: camera, root: .more), [.camera])
        for root in [CutoutAppRoute.devicePicker, .rideMap, .eucRide, .tune, .vescRide] {
            XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: camera, root: root), [])
            XCTAssertEqual(CutoutAppRoute.replacingStackNavigationPath([], in: camera, root: root), camera)
        }
        XCTAssertEqual(CutoutAppRoute.replacingStackNavigationPath([], in: camera, root: .more), [.more])
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: [.capture], root: .devicePicker), [.capture])
        XCTAssertEqual(CutoutAppRoute.stackNavigationPath(for: [.capture], root: .more), [])
    }

    func testNativePushesKeepTheTabRootForLinksAndBackGestures() {
        let camera = CutoutAppRoute.replacingStackNavigationPath([.camera], in: [.more])
        XCTAssertEqual(camera, CutoutAppRoute.navigationPath(for: .camera))
        let detail = CutoutAppRoute.replacingStackNavigationPath([.rideMapDetail(rideID: "ride")], in: [.rideMap])
        XCTAssertEqual(detail, CutoutAppRoute.navigationPath(for: .rideMapDetail(rideID: "ride")))
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: [.capture]), .devicePicker)
    }

    func testConnectionLossKeepsStandaloneMapNavigation() {
        XCTAssertTrue(CutoutAppRoute.rideMap.preservesNavigationOnConnectionLoss)
        XCTAssertTrue(CutoutAppRoute.capture.preservesNavigationOnConnectionLoss)
        XCTAssertTrue(CutoutAppRoute.camera.preservesNavigationOnConnectionLoss)
        XCTAssertTrue(CutoutAppRoute.rideMapDetail(rideID: "ride-1").preservesNavigationOnConnectionLoss)
        XCTAssertFalse(CutoutAppRoute.eucRide.preservesNavigationOnConnectionLoss)
    }

    func testDisconnectCommandRequiresAConnection() {
        XCTAssertFalse(CutoutNavigationCommands.canDisconnect(currentRoute: .rideMap, hasConnection: false))
        XCTAssertFalse(CutoutNavigationCommands.canDisconnect(currentRoute: .rideMap, hasConnection: true))
        XCTAssertTrue(CutoutNavigationCommands.canDisconnect(currentRoute: .eucRide, hasConnection: true))
        XCTAssertTrue(CutoutNavigationCommands.canDisconnect(currentRoute: .vescRide, hasConnection: true))
        XCTAssertFalse(CutoutNavigationCommands.canDisconnect(currentRoute: .eucRide, hasConnection: false))
        XCTAssertFalse(CutoutNavigationCommands.canDisconnect(currentRoute: .more, hasConnection: true))
        XCTAssertFalse(CutoutNavigationCommands.canDisconnect(currentRoute: .devicePicker, hasConnection: true))
    }

    func testConnectedMapRoutesUseTheDeviceFamilyAndSelectMap() {
        let eucTabs = CutoutAppRoute.rideMap.availableNavigationTabs(for: .electricUnicycle)
        let vescTabs = CutoutAppRoute.rideMapDetail(rideID: "ride-1")
            .availableNavigationTabs(for: nil, protocolFamily: .vesc)

        XCTAssertEqual(eucTabs.map(\.id), [.ride, .lighting, .camera, .map, .tune])
        XCTAssertEqual(vescTabs.map(\.id), [.ride, .lighting, .camera, .map, .tune])
        XCTAssertEqual(eucTabs.first(where: { $0.isSelected })?.id, .map)
        XCTAssertEqual(vescTabs.first(where: { $0.isSelected })?.id, .map)
    }

    func testNestedPackRouteSurvivesSharedTabRendering() throws {
        let nestedPackRoute = CutoutAppRoute.eucPack(.bmsCellDetail(7))
        let tabs = nestedPackRoute.availableNavigationTabs(for: .electricUnicycle)

        let rideTab = try XCTUnwrap(tabs.first(where: { $0.id == .ride }))
        let cameraTab = try XCTUnwrap(tabs.first(where: { $0.id == .camera }))
        let mapTab = try XCTUnwrap(tabs.first(where: { $0.id == .map }))
        let tuneTab = try XCTUnwrap(tabs.first(where: { $0.id == .tune }))
        XCTAssertEqual(nestedPackRoute.destination(for: rideTab), .eucRide)
        XCTAssertEqual(nestedPackRoute.destination(for: cameraTab), .camera)
        XCTAssertEqual(nestedPackRoute.destination(for: mapTab), .rideMap)
        XCTAssertEqual(nestedPackRoute.destination(for: tuneTab), nestedPackRoute)
        let vescTuneTab = try XCTUnwrap(
            CutoutAppRoute.vescDebug.availableNavigationTabs(for: nil, protocolFamily: .vesc)
                .first(where: { $0.id == .tune })
        )
        XCTAssertEqual(
            CutoutAppRoute.vescDebug.destination(for: vescTuneTab),
            .vescDebug
        )
    }

    func testUnavailableTabHasNoDestination() throws {
        let unavailableLogsTab = try XCTUnwrap(
            CutoutAppRoute.vescRide.navigationTabs(for: nil, protocolFamily: .vesc)
                .first(where: { $0.id == .logs })
        )

        XCTAssertNil(CutoutAppRoute.vescRide.destination(for: unavailableLogsTab))
    }

    func testOnlyLivePhaseOpensTheRideSurface() {
        XCTAssertFalse(SessionConnectionPhase.connecting(model: .falcon).opensRideScreen)
        XCTAssertFalse(SessionConnectionPhase.discoveringServices.opensRideScreen)
        XCTAssertFalse(SessionConnectionPhase.subscribing.opensRideScreen)
        XCTAssertTrue(SessionConnectionPhase.live.opensRideScreen)
        XCTAssertFalse(SessionConnectionPhase.starting.opensRideScreen)
        XCTAssertFalse(SessionConnectionPhase.scanning.opensRideScreen)
    }

    func testOnlyConnectedSelectionExposesRideNavigationTabs() {
        let selections = [
            ConnectionSelection(
                platformIdentifier: "euc-1",
                title: "NOSFET Aero",
                route: .electricUnicycle,
                protocolFamily: .veteranLeaperkimNosfet
            ),
            ConnectionSelection(
                platformIdentifier: "vesc-1",
                title: "VESC",
                route: nil,
                protocolFamily: .vesc
            ),
        ]
        for selection in selections {
            let retry = SessionConnectionRetry(
                platformIdentifier: selection.platformIdentifier,
                attempt: 1,
                deadline: MonotonicMilliseconds(0),
                failure: .connectFailed("timed out")
            )
            let nonConnected: [ConnectionState] = [
                .picker,
                .identified(selection),
                .connecting(selection, phase: .discoveringServices),
                .retrying(selection, retry: retry),
                .failed(selection, .connectFailed("timed out")),
            ]
            for state in nonConnected {
                XCTAssertNil(state.connectedSelection)
                for route in [
                    CutoutAppRoute.devicePicker, .rideMap, .more, .camera, .lighting(.euc),
                    .rideMapDetail(rideID: "r1"),
                ] {
                    let tabs = route.primaryNavigationTabs(
                        for: state.connectedSelection?.route,
                        protocolFamily: state.connectedSelection?.protocolFamily
                    )
                    XCTAssertEqual(tabs.map(\.id), [.devices, .map, .more])
                }
            }

            let connected = ConnectionState.connected(selection).connectedSelection
            XCTAssertEqual(connected, selection)
            for route in [CutoutAppRoute.rideMap, .more, .camera, .lighting(.euc)] {
                let tabs = route.primaryNavigationTabs(
                    for: connected?.route,
                    protocolFamily: connected?.protocolFamily
                )
                XCTAssertEqual(tabs.map(\.id), [.ride, .map, .tune, .more])
            }
        }

        let lastRidePath = CutoutAppRoute.navigationPath(for: .rideMapDetail(rideID: "r1"))
        let lastRideRoot = CutoutAppRoute.navigationRoot(for: lastRidePath)
        XCTAssertEqual(lastRideRoot, .rideMap)
        XCTAssertEqual(
            lastRideRoot.primaryNavigationTabs(for: nil).filter(\.isSelected).map(\.id),
            [.map]
        )

        let pushedFromDevices: [CutoutAppRoute] = [.rideMapDetail(rideID: "r1")]
        XCTAssertEqual(CutoutAppRoute.navigationRoot(for: pushedFromDevices), .devicePicker)
        XCTAssertEqual(
            CutoutAppRoute.stackNavigationPath(for: pushedFromDevices, root: .devicePicker),
            [.rideMapDetail(rideID: "r1")]
        )
        XCTAssertEqual(pushedFromDevices.dropLast(), [])
    }

    @MainActor
    func testMoreToolsSearchOrderAndSynonymsMatchHorizonContract() {
        XCTAssertEqual(MoreToolsView.filteredShortcuts(for: ""), [.lighting, .camera, .watches])
        XCTAssertEqual(
            MoreToolsView.filteredRows(for: "", musicSubtitle: "Apple Music"),
            [.garage, .music, .captures, .permissions, .account, .report, .help]
        )

        XCTAssertEqual(MoreToolsView.filteredShortcuts(for: "lights"), [.lighting])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "notifications", musicSubtitle: "Apple Music"), [.permissions])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "playback", musicSubtitle: "Apple Music"), [.music])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "diagnostics", musicSubtitle: "Apple Music"), [.captures])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "support", musicSubtitle: "Apple Music"), [.report, .help])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "feedback", musicSubtitle: "Apple Music"), [.report])
        XCTAssertEqual(MoreToolsView.filteredRows(for: "unknown device", musicSubtitle: "Apple Music"), [.report])
        XCTAssertTrue(MoreToolsView.matchesPhoneSettings(query: "alarms"))
        XCTAssertTrue(MoreToolsView.matchesPhoneSettings(query: "display"))

        XCTAssertTrue(MoreToolsView.filteredShortcuts(for: "zzz-no-match").isEmpty)
        XCTAssertTrue(MoreToolsView.filteredRows(for: "zzz-no-match", musicSubtitle: "Apple Music").isEmpty)
        XCTAssertFalse(MoreToolsView.matchesPhoneSettings(query: "zzz-no-match"))
    }

    func testPreviewPopRestoresTheDisplayScreenOnItsOriginalTab() {
        for origin: [CutoutAppRoute] in [[.tune], [.more, .phoneSettings]] {
            for vehicle in [CutoutAppRoute.eucRide, .vescRide] {
                var path = origin + [.rideDisplay, vehicle]
                XCTAssertEqual(CutoutAppRoute.ridePreview(in: path), vehicle)
                XCTAssertEqual(CutoutAppRoute.navigationRoot(for: path), origin.first)
                path.removeLast()
                XCTAssertEqual(path.last, .rideDisplay)
                XCTAssertNil(CutoutAppRoute.ridePreview(in: path))
                XCTAssertNil(CutoutAppRoute.ridePreview(in: [vehicle]))
            }
        }
    }

    func testMoreDestinationsSelectMoreTabAcrossConnectionStates() {
        let moreDestinations: [CutoutAppRoute] = [
            .music, .camera, .lighting(.euc), .garage, .watches, .captures, .permissions, .phoneSettings, .account,
            .help,
        ]
        for route in moreDestinations {
            XCTAssertTrue(route.preservesNavigationOnConnectionLoss)
            XCTAssertEqual(CutoutAppRoute.navigationRoot(for: CutoutAppRoute.navigationPath(for: route)), .more)

            let disconnectedTabs = route.primaryNavigationTabs(for: nil)
            XCTAssertEqual(
                disconnectedTabs.map(\.id), [.devices, .map, .more], "Unexpected disconnected tabs for \(route)")
            XCTAssertEqual(
                disconnectedTabs.filter(\.isSelected).map(\.id), [.more],
                "Expected More selected when disconnected for \(route)")

            let eucTabs = route.primaryNavigationTabs(for: .electricUnicycle)
            XCTAssertEqual(eucTabs.map(\.id), [.ride, .map, .tune, .more], "Unexpected EUC tabs for \(route)")
            XCTAssertEqual(
                eucTabs.filter(\.isSelected).map(\.id), [.more], "Expected More selected for EUC on \(route)")

            let vescTabs = route.primaryNavigationTabs(for: nil, protocolFamily: .vesc)
            XCTAssertEqual(vescTabs.map(\.id), [.ride, .map, .tune, .more], "Unexpected VESC tabs for \(route)")
            XCTAssertEqual(
                vescTabs.filter(\.isSelected).map(\.id), [.more], "Expected More selected for VESC on \(route)")
        }
    }

    func testPickerStatusNeverShowsScanningWhenBluetoothIsUnavailableOrScanStateIsMissing() {
        XCTAssertEqual(
            DevicePickerConnectionPresentation(
                scanState: nil,
                phase: .bluetoothUnavailable(rawState: 4)
            ),
            .init(title: "Bluetooth unavailable", showsActivity: false, symbolName: "bolt.slash.fill")
        )
        XCTAssertEqual(
            DevicePickerConnectionPresentation(scanState: nil, phase: .starting),
            .init(title: "Starting Bluetooth…", showsActivity: false, symbolName: "bolt.horizontal.circle")
        )
        XCTAssertEqual(
            DevicePickerConnectionPresentation(
                scanState: .scanning,
                phase: .scanning
            ),
            .init(title: "Scanning Bluetooth", showsActivity: true)
        )
    }

    func testPickerStatusUsesTypedSymbolsForNonScanningStates() {
        XCTAssertEqual(
            DevicePickerConnectionPresentation(
                scanState: nil,
                phase: .bluetoothUnavailable(rawState: 4)
            ).symbolName,
            "bolt.slash.fill"
        )
        XCTAssertEqual(
            DevicePickerConnectionPresentation(
                scanState: nil,
                phase: .failed(.connectFailed("timed out"))
            ).symbolName,
            "xmark.octagon.fill"
        )
        XCTAssertEqual(
            DevicePickerConnectionPresentation(scanState: nil, phase: .live).symbolName,
            "checkmark.circle.fill"
        )
    }

    func testPickerPermissionDenialUsesDistinctVisualAndSpokenRecovery() {
        XCTAssertEqual(
            DevicePickerConnectionPresentation(scanState: nil, phase: .bluetoothPermissionDenied),
            .init(
                title: "Bluetooth permission denied",
                showsActivity: false,
                symbolName: "lock.slash.fill"
            )
        )
        XCTAssertEqual(
            SessionConnectionPhase.bluetoothPermissionDenied.accessibilityAnnouncement,
            "Bluetooth permission denied. Allow Bluetooth access in Settings to scan for rides."
        )
    }

    func testConnectionAnnouncementsCoverMeaningfulTransitionsWithoutChatter() {
        XCTAssertNil(SessionConnectionPhase.starting.accessibilityAnnouncement)
        XCTAssertNil(SessionConnectionPhase.scanning.accessibilityAnnouncement)
        XCTAssertNil(SessionConnectionPhase.discoveringServices.accessibilityAnnouncement)
        XCTAssertNil(SessionConnectionPhase.subscribing.accessibilityAnnouncement)
        XCTAssertEqual(
            SessionConnectionPhase.bluetoothUnavailable(rawState: 4).accessibilityAnnouncement,
            "Bluetooth unavailable. Turn on Bluetooth to reconnect."
        )
        XCTAssertEqual(
            SessionConnectionPhase.connecting(model: .falcon).accessibilityAnnouncement,
            "Connecting to Falcon."
        )
        XCTAssertEqual(SessionConnectionPhase.live.accessibilityAnnouncement, "Connected.")
        XCTAssertEqual(
            SessionConnectionPhase.failed(.connectFailed("timed out")).accessibilityAnnouncement,
            "Connection failed. Choose a device to try again. Connect failed: timed out"
        )
        XCTAssertEqual(
            SessionConnectionPhase.failed(.identificationFailed(.timedOut)).accessibilityAnnouncement,
            "Connection failed. Choose a device to try again. Device identification timed out"
        )
        XCTAssertEqual(
            SessionConnectionPhase.failed(.identificationFailed(.malformedResponse)).accessibilityAnnouncement,
            "Connection failed. Choose a device to try again. Device returned an invalid identification response"
        )
        XCTAssertEqual(
            SessionConnectionPhase.failed(.identificationFailed(.conflictingEvidence)).accessibilityAnnouncement,
            "Connection failed. Choose a device to try again. Device identification failed"
        )
        XCTAssertEqual(
            SessionConnectionPhase.failed(.identificationFailed(.unsupported)).accessibilityAnnouncement,
            "Connection failed. Choose a device to try again. Device identification unsupported"
        )
    }

    func testConnectionAnnouncementsSpeakRejectedPickerActionOnlyOnce() {
        var announcements = ConnectionAccessibilityAnnouncements()
        announcements.beginUserInitiatedAttempt()
        let rejectedAction = DevicePickerScanState.failed("Device is no longer available")

        XCTAssertEqual(
            announcements.next(for: rejectedAction),
            "Device is no longer available"
        )
        XCTAssertNil(announcements.next(for: .failed(.connectFailed("timed out"))))
    }

    func testReconnectLoopAnnouncesConnectionLossOnlyOnce() {
        var announcements = ConnectionAccessibilityAnnouncements()
        let messages = [
            SessionConnectionPhase.discoveringServices,
            .subscribing,
            .failed(.connectFailed("timed out")),
            .scanning,
            .discoveringServices,
            .failed(.connectFailed("still timed out")),
        ].compactMap { announcements.next(for: $0) }

        XCTAssertEqual(messages, ["Connection failed. Choose a device to try again. Connect failed: timed out"])
        XCTAssertEqual(announcements.next(for: .live), "Connected.")
        XCTAssertEqual(
            announcements.next(for: .failed(.connectFailed("lost after connecting"))),
            "Connection failed. Choose a device to try again. Connect failed: lost after connecting"
        )

        announcements.beginUserInitiatedAttempt()
        XCTAssertEqual(
            announcements.next(for: .failed(.connectFailed("timed out again"))),
            "Connection failed. Choose a device to try again. Connect failed: timed out again"
        )
    }

    func testReconnectStateAnnouncesRetryOnlyOnce() {
        let selection = ConnectionSelection(
            platformIdentifier: "vesc-1234",
            title: "VESC",
            route: nil, protocolFamily: .vesc
        )
        let retry = SessionConnectionRetry(
            platformIdentifier: selection.platformIdentifier,
            attempt: 1,
            deadline: MonotonicMilliseconds(0),
            failure: .connectFailed("timed out")
        )
        var announcements = ConnectionAccessibilityAnnouncements()

        XCTAssertEqual(
            announcements.next(for: .retrying(selection, retry: retry)),
            "Connection lost. Retrying connection."
        )
        XCTAssertNil(announcements.next(for: .retrying(selection, retry: retry)))
    }

    func testReconnectStateAnnouncesAgainAfterConnectionRestores() {
        let selection = ConnectionSelection(
            platformIdentifier: "vesc-1234",
            title: "VESC",
            route: nil, protocolFamily: .vesc
        )
        let retry = SessionConnectionRetry(
            platformIdentifier: selection.platformIdentifier,
            attempt: 1,
            deadline: MonotonicMilliseconds(0),
            failure: .connectFailed("timed out")
        )
        var announcements = ConnectionAccessibilityAnnouncements()

        XCTAssertEqual(
            announcements.next(for: .retrying(selection, retry: retry)),
            "Connection lost. Retrying connection."
        )
        XCTAssertNil(announcements.next(for: .connected(selection)))
        XCTAssertEqual(
            announcements.next(for: .retrying(selection, retry: retry)),
            "Connection lost. Retrying connection."
        )
    }

    func testSafetyAnnouncementCopyResolvesFromTheAppCatalog() {
        XCTAssertEqual(
            localizedAppText("accessibility.euc_warning.caution"),
            "Caution. Riding headroom is getting low."
        )
        XCTAssertEqual(
            localizedAppText("accessibility.euc_warning.reduce_acceleration"),
            "Warning. Reduce acceleration."
        )
        XCTAssertEqual(
            localizedAppText("accessibility.euc_warning.limp_home"),
            "Critical warning. Slow down and stop safely."
        )
        XCTAssertEqual(
            localizedAppText("accessibility.vesc_warning.duty_pushback"),
            "Warning. Pushback soon. Reduce acceleration."
        )
        XCTAssertEqual(localizedAppText("vesc.warning.wheelslip"), "Wheel slip")
        let stopCopy: [(String, String)] = [
            ("vesc.stop.pitch", "Stopped: pitch"),
            ("vesc.stop.roll", "Stopped: roll"),
            ("vesc.stop.switch_half", "Half-footpad stop"),
            ("vesc.stop.switch_full", "Footpad stop"),
            ("vesc.stop.reverse", "Reverse stop"),
            ("vesc.stop.quick_stop", "Quick stop"),
            ("vesc.stop.detail", "Board stopped balancing. Re-engage only when safe."),
        ]
        for (key, expected) in stopCopy {
            XCTAssertEqual(localizedAppText(key), expected)
        }
        XCTAssertEqual(
            localizedAppText("accessibility.bms_alert.warning"),
            "Battery warning. Check BMS details."
        )
        XCTAssertEqual(
            localizedAppText("accessibility.bms_alert.critical"),
            "Critical battery warning. Check BMS details."
        )
    }

    func testLiveActivityLifecycleErrorsHaveVisibleAndAccessiblePresentation() {
        XCTAssertEqual(
            LiveActivityRideLifecycleError.authorizationDenied.accessibilityAnnouncement,
            "Live Activity permission is unavailable."
        )
        XCTAssertEqual(
            LiveActivityRideLifecycleError.requestFailed.accessibilityAnnouncement,
            "Couldn't start the Live Activity."
        )
        XCTAssertEqual(
            LiveActivityRideLifecycleError.activityUnavailable.accessibilityAnnouncement,
            "The Live Activity is unavailable."
        )

        XCTAssertEqual(
            LiveActivityRideLifecycleError.authorizationDenied.failurePresentation,
            LiveActivityFailurePresentation(
                message: "Live Activity permission is unavailable.",
                actionTitle: "Open Settings",
                action: .openSettings
            )
        )
        XCTAssertEqual(
            LiveActivityRideLifecycleError.requestFailed.failurePresentation,
            LiveActivityFailurePresentation(
                message: "Couldn't start the Live Activity.",
                actionTitle: "Try Again",
                action: .retry
            )
        )
        XCTAssertEqual(
            LiveActivityRideLifecycleError.activityUnavailable.failurePresentation,
            LiveActivityFailurePresentation(
                message: "The Live Activity is unavailable.",
                actionTitle: "Try Again",
                action: .retry
            )
        )
    }

    func testSafetyAnnouncementsCoverTypedEscalationsWithoutTelemetryChatter() {
        XCTAssertNil(EucRideWarningSeverity.normal.accessibilityAnnouncement)
        XCTAssertEqual(
            EucRideWarningSeverity.caution.accessibilityAnnouncement,
            "Caution. Riding headroom is getting low."
        )
        XCTAssertEqual(
            EucRideWarningSeverity.reduceAcceleration.accessibilityAnnouncement,
            "Warning. Reduce acceleration."
        )
        XCTAssertEqual(
            EucRideWarningSeverity.limpHome.accessibilityAnnouncement,
            "Critical warning. Slow down and stop safely."
        )
        XCTAssertNil(EucRideWarningSeverity.unavailable.accessibilityAnnouncement)
        XCTAssertNil(EucRideWarningSeverity.failed.accessibilityAnnouncement)

        XCTAssertNil(VescRideWarning.none.accessibilityAnnouncement)
        let vescAnnouncements: [(VescRideWarning, String)] = [
            (.lowVoltage, "Warning. Controller voltage is low. Slow down and stop safely."),
            (.highVoltage, "Warning. Controller voltage is high. Stop safely."),
            (.mosfetTemperature, "Warning. Controller temperature is high. Stop safely and let it cool."),
            (.motorTemperature, "Warning. Motor temperature is high. Stop safely and let it cool."),
            (.current, "Warning. Current limit reached. Reduce acceleration."),
            (.dutyPushback, "Warning. Pushback soon. Reduce acceleration."),
            (.speedPushback, "Warning. Speed pushback. Reduce speed."),
            (.temperaturePushback, "Warning. Temperature pushback. Stop safely and let the board cool."),
            (.wheelslip, "Warning. Wheel slip detected. Reduce acceleration and regain control."),
            (.sensors, "Warning. Stop safely and check the board sensors."),
            (.lowBattery, "Warning. Battery is low. Slow down and stop safely."),
            (.error, "Critical warning. Controller error. Stop safely."),
            (.bmsConnection, "Critical warning. Battery-management connection failed. Stop safely."),
        ]
        for (warning, announcement) in vescAnnouncements {
            XCTAssertEqual(warning.accessibilityAnnouncement, announcement)
        }
        XCTAssertNil(VescRideWarning.unknown.accessibilityAnnouncement)

        let stopAnnouncements: [(VescRideStopReason, String)] = [
            (.pitch, "Board stopped balancing because of pitch. Re-engage only when safe."),
            (.roll, "Board stopped balancing because of roll. Re-engage only when safe."),
            (.switchHalf, "Board stopped balancing because half the footpad released. Re-engage only when safe."),
            (.switchFull, "Board stopped balancing because the footpad released. Re-engage only when safe."),
            (.reverse, "Board stopped with reverse-stop. Re-engage only when safe."),
            (.quickStop, "Board quick-stopped. Re-engage only when safe."),
        ]
        XCTAssertNil(VescRideStopReason.none.accessibilityAnnouncement)
        for (reason, announcement) in stopAnnouncements {
            XCTAssertEqual(reason.accessibilityAnnouncement, announcement)
        }
    }

    func testBmsAnnouncementUsesHighestTypedGroupSeverity() {
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "test",
                seriesGroupCount: 3,
                parallelCount: 1,
                packCount: 1,
                bmsCount: 1,
                confidence: .verified
            ),
            groups: [
                BmsGroupSnapshot(index: 0, alertLevel: .nominal),
                BmsGroupSnapshot(index: 1, alertLevel: .critical),
                BmsGroupSnapshot(index: 2, alertLevel: .warning),
            ]
        )

        XCTAssertEqual(snapshot.accessibilityAlertLevel, .critical)
        XCTAssertEqual(
            snapshot.accessibilityAlertLevel.accessibilityAnnouncement,
            "Critical battery warning. Check BMS details."
        )
        XCTAssertNil(BmsAlertLevel.nominal.accessibilityAnnouncement)
        XCTAssertNil(BmsAlertLevel.unknown.accessibilityAnnouncement)
    }

    func testConnectionLossStatesResetLightingRestoreEligibility() {
        let resetStates: [MelkLightingPeripheralState] = [
            .scanning,
            .connecting,
            .retrying(attempt: 1, delayMilliseconds: 250),
            .disconnected,
            .failed("Bluetooth unavailable"),
        ]
        let stableStates: [MelkLightingPeripheralState] = [
            .idle,
            .discovering,
            .ready,
        ]

        XCTAssertTrue(resetStates.allSatisfy(\.resetsRestoreEligibility))
        XCTAssertTrue(stableStates.allSatisfy { !$0.resetsRestoreEligibility })
    }

    @MainActor
    func testLightingRouteModelUsesInjectedSessionLifecycle() throws {
        let suiteName = "CutoutAppRouteTests.lightingSession"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )

        model.start()
        XCTAssertEqual(fake.startCalls, [nil])
        model.stopIfUnpaired()
        XCTAssertEqual(fake.stopCalls, 1)
    }

    @MainActor
    func testOpeningLightingForwardsResumeToAnAlreadyRunningSession() async throws {
        let suiteName = "CutoutAppRouteTests.lightingResume"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: LightingAccessoryPersistence(defaults: defaults))
        model.start()
        fake.onStateChange?(.failed("Accessory reconnect exhausted"))
        for _ in 0..<10 { await Task.yield() }
        model.start()
        XCTAssertEqual(fake.startCalls, [nil, nil])
        XCTAssertEqual(fake.stopCalls, 0)
        // Rust chooses the transition; reopening does not invent a Swift state.
        XCTAssertEqual(model.connectionState, .failed("Accessory reconnect exhausted"))
        fake.onStateChange?(.idle)
        for _ in 0..<10 { await Task.yield() }
        XCTAssertEqual(model.connectionState, .idle)
    }

    @MainActor
    func testRememberedLightingForwardsResumeWithTheSameControllerIdentity() async throws {
        let suiteName = "CutoutAppRouteTests.lightingRememberedResume"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: identifier))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.startIfRemembered()
        fake.onStateChange?(.disconnected)
        for _ in 0..<10 { await Task.yield() }
        model.startIfRemembered()
        XCTAssertEqual(fake.startCalls, [identifier, identifier])
        XCTAssertEqual(fake.stopCalls, 0)
    }

    @MainActor
    func testLightingForgetClearsStoppedAccessoryPresentation() async throws {
        let suiteName = "CutoutAppRouteTests.lightingForget"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )
        model.start()
        fake.emitIdentity(
            MelkLightingPeripheralIdentity(
                name: "MELK-OC21 6A",
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
                rssi: -40
            )
        )
        fake.emitState(.ready)
        await Task.yield()

        XCTAssertTrue(model.isReady)
        XCTAssertNotNil(model.peripheralIdentifier)
        model.forgetAccessory()

        XCTAssertFalse(model.isReady)
        XCTAssertNil(model.peripheralIdentifier)
        XCTAssertNil(model.peripheralName)
        XCTAssertEqual(model.connectionState, .idle)
    }

    @MainActor
    func testLightingEffectSelectionAppliesImmediately() throws {
        let suiteName = "CutoutAppRouteTests.lightingEffectImmediate"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )
        model.start()
        fake.emitState(.ready)
        LightingPlaybackControls(model: model, page: .effects).selectPattern(16, speed: 128)

        XCTAssertEqual(fake.stateRequests.last?.playback, .effect(pattern: 16, speed: 128))
        LightingPlaybackControls(model: model, page: .effects).selectPattern(22, speed: 64)
        XCTAssertEqual(fake.stateRequests.last?.playback, .effect(pattern: 22, speed: 64))
    }

    @MainActor
    func testLightingRouteModelsKeepSimultaneousControllersIsolated() throws {
        let suiteNames = [
            "CutoutAppRouteTests.lightingSessionA",
            "CutoutAppRouteTests.lightingSessionB",
        ]
        let defaults = try suiteNames.map { name in
            let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
            defaults.removePersistentDomain(forName: name)
            return defaults
        }
        defer {
            for (name, defaults) in zip(suiteNames, defaults) {
                defaults.removePersistentDomain(forName: name)
            }
        }

        let sessionA = TestLightingSession()
        let sessionB = TestLightingSession()
        let modelA = LightingRouteModel(
            session: sessionA,
            persistence: LightingAccessoryPersistence(defaults: defaults[0])
        )
        let modelB = LightingRouteModel(
            session: sessionB,
            persistence: LightingAccessoryPersistence(defaults: defaults[1])
        )

        modelA.start()
        modelB.start()
        modelA.setPower(true)
        modelB.setSolidColor(red: 1, green: 2, blue: 3)

        XCTAssertEqual(sessionA.startCalls, [nil])
        XCTAssertEqual(sessionB.startCalls, [nil])
        XCTAssertEqual(sessionA.powerRequests, [true])
        XCTAssertTrue(sessionA.colorRequests.isEmpty)
        XCTAssertEqual(sessionB.colorRequests, ["1,2,3"])
        XCTAssertTrue(sessionB.powerRequests.isEmpty)

        modelA.stop()
        XCTAssertEqual(sessionA.stopCalls, 1)
        XCTAssertEqual(sessionB.stopCalls, 0)
        modelB.stop()
        XCTAssertEqual(sessionB.stopCalls, 1)
    }

    @MainActor
    func testLightingRouteModelPublishesPresetChanges() throws {
        let suiteName = "CutoutAppRouteTests.lightingPresets"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(
            persistence.ensureRecord(
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
            )
        )
        let model = LightingRouteModel(
            session: TestLightingSession(),
            persistence: persistence
        )
        model.setPower(true)
        model.markConfirmed()

        let flag = ObservationFlag()
        withObservationTracking {
            _ = model.presets
        } onChange: {
            flag.value = true
        }

        model.savePreset(named: "Night")

        XCTAssertTrue(flag.value)
        XCTAssertEqual(model.presets.map(\.name), ["Night"])
    }

    @MainActor
    func testLightingRouteModelMarksPendingCommandUnconfirmedAfterLinkLoss() async throws {
        let suiteName = "CutoutAppRouteTests.lightingPendingCommand"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.start()

        fake.emitState(.ready)
        await Task.yield()
        model.setPower(true)
        XCTAssertEqual(model.commandStatus, .requested)

        fake.emitState(.retrying(attempt: 1, delayMilliseconds: 250))
        await Task.yield()

        XCTAssertEqual(model.commandStatus, .unconfirmed)
    }

    @MainActor
    func testLightingRouteModelReportsCommandRefusalWhenDisconnected() throws {
        let suiteName = "CutoutAppRouteTests.lightingRefusal"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        fake.powerResult = false
        let model = LightingRouteModel(session: fake, persistence: LightingAccessoryPersistence(defaults: defaults))

        model.setPower(true)

        XCTAssertEqual(model.controlError, "Power not sent.")
        XCTAssertEqual(model.commandStatus, .idle)
    }

    @MainActor
    func testLightingRouteModelClearsCommandErrorAfterRecovery() throws {
        let suiteName = "CutoutAppRouteTests.lightingRefusalRecovery-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        fake.powerResult = false
        let model = LightingRouteModel(session: fake, persistence: LightingAccessoryPersistence(defaults: defaults))
        model.setPower(true)
        XCTAssertNotNil(model.controlError)

        fake.powerResult = true
        model.setPower(true)

        XCTAssertNil(model.controlError)
        XCTAssertEqual(model.commandStatus, .requested)
    }

    @MainActor
    func testLightingRouteModelCountsOneNotificationOnce() async throws {
        let suiteName = "CutoutAppRouteTests.lightingNotification"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: LightingAccessoryPersistence(defaults: defaults))
        model.start()

        fake.emitNotification(Data([0x59, 0x42]))
        await Task.yield()

        XCTAssertEqual(model.notificationCount, 1)
        XCTAssertEqual(model.records.filter { $0.text == "FFF4 notification received" }.count, 1)
    }

    @MainActor
    func testLightingRouteModelPersistsOnlyStableConnectionStates() async throws {
        let suiteName = "CutoutAppRouteTests.lightingConnectionState"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.start()
        func persistedRecord() throws -> MobileRgbLightingAccessoryRecord {
            let data = try XCTUnwrap(defaults.data(forKey: "lighting.accessories.store"))
            let store = try MobileRgbLightingAccessoryStore.decode(bytes: data)
            return try XCTUnwrap(store.selectVehicle(vehicleIdentifier: nil))
        }

        let transientStates: [MelkLightingPeripheralState] = [
            .scanning,
            .connecting,
            .discovering,
            .retrying(attempt: 1, delayMilliseconds: 250),
            .failed("Bluetooth unavailable"),
        ]
        for state in transientStates {
            fake.emitState(state)
            await Task.yield()
            let record = try persistedRecord()
            XCTAssertEqual(record.connection(), .unknown, "unexpected persisted state for \(state)")
        }

        fake.emitState(.ready)
        await Task.yield()
        var record = try persistedRecord()
        XCTAssertEqual(record.connection(), .ready)

        fake.emitState(.disconnected)
        await Task.yield()
        record = try persistedRecord()
        XCTAssertEqual(record.connection(), .disconnected)
    }

    @MainActor
    func testLightingRouteModelRestoresConfirmedStateForRememberedIdentity() async throws {
        let suiteName = "CutoutAppRouteTests.lightingRestore"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let platformIdentifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: platformIdentifier))
        let requested = MobileMelkLightingRestoreStateDto(
            powerOn: true,
            red: 12,
            green: 34,
            blue: 56,
            brightness: 78
        )
        try persistence.confirm(requested)
        persistence.setRestoreEnabled(true)

        let fake = TestLightingSession()
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )

        model.start()
        XCTAssertEqual(fake.startCalls, [platformIdentifier])
        fake.emitIdentity(
            MelkLightingPeripheralIdentity(
                name: "MELK-OC21 6A",
                platformIdentifier: platformIdentifier,
                rssi: -40
            )
        )
        fake.emitRecord("candidate=MELK-OC21 6A id=\(platformIdentifier) rssi=-40")
        await Task.yield()
        fake.emitState(.ready)
        await Task.yield()

        XCTAssertEqual(fake.stateRequests, [requested])
        XCTAssertTrue(fake.powerRequests.isEmpty)
        XCTAssertEqual(model.commandStatus, .requested)
    }

    @MainActor
    func testLightingRouteModelUsesConfirmedPowerForInitialToggle() throws {
        let suiteName = "CutoutAppRouteTests.lightingPowerState"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        let confirmedOn = MobileMelkLightingRestoreStateDto(
            powerOn: true, red: 1, green: 2, blue: 3, brightness: 50
        )
        try persistence.confirm(confirmedOn)
        persistence.setRestoreEnabled(true)

        let model = LightingRouteModel(
            session: TestLightingSession(),
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )

        XCTAssertTrue(model.requestedPowerOn)
    }

    @MainActor
    func testLightingRouteModelStopsMusicThroughTheValidatedStatePath() throws {
        let suiteName = "CutoutAppRouteTests.lightingMusic"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)

        model.setPlayback(.music(effect: 1, sensitivity: 50))
        model.stopMusic()

        XCTAssertEqual(model.requestedPlayback, .solid)
        XCTAssertEqual(fake.stateRequests.last?.playback, .solid)
    }

    @MainActor
    func testLightingRouteModelRejectsRestoreBatchWithoutChangingState() async throws {
        let suiteName = "CutoutAppRouteTests.lightingRestoreFailure"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let platformIdentifier = "B1C2D3E4-F5A6-4789-ABCD-0123456789AB"
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: platformIdentifier))
        let requested = MobileMelkLightingRestoreStateDto(
            powerOn: true,
            red: 90,
            green: 80,
            blue: 70,
            brightness: 60
        )
        try persistence.confirm(requested)
        persistence.setRestoreEnabled(true)

        let fake = TestLightingSession()
        fake.stateResult = false
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )

        model.start()
        fake.emitIdentity(
            MelkLightingPeripheralIdentity(
                name: "MELK-OC21 6A",
                platformIdentifier: platformIdentifier,
                rssi: -40
            )
        )
        fake.emitRecord("candidate=MELK-OC21 6A id=\(platformIdentifier) rssi=-40")
        await Task.yield()
        fake.emitState(.ready)
        await Task.yield()

        XCTAssertEqual(fake.stateRequests, [requested])
        XCTAssertTrue(fake.powerRequests.isEmpty)
        XCTAssertTrue(fake.colorRequests.isEmpty)
        XCTAssertTrue(fake.brightnessRequests.isEmpty)
        XCTAssertEqual(model.commandStatus, .idle)
    }

    @MainActor
    func testLightingPlaybackPresetDoesNotRequireManualConfirmation() throws {
        let suiteName = "CutoutAppRouteTests.playbackPreset"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.setPlayback(.effect(pattern: 16, speed: 75))
        XCTAssertEqual(model.requestedPlayback, .effect(pattern: 16, speed: 75))
        XCTAssertEqual(model.commandStatus, .requested)
        XCTAssertTrue(model.canSavePreset)
        model.savePreset(named: "Effect")
        let preset = try XCTUnwrap(model.presets.first)
        XCTAssertEqual(preset.requested.playback, .effect(pattern: 16, speed: 75))
        model.setSolidColor(red: 255, green: 0, blue: 0)
        XCTAssertNil(fake.stateRequests.last?.playback)
        model.applyPreset(preset)
        XCTAssertEqual(fake.stateRequests.last, preset.requested)
        fake.stateResult = false
        model.setPlayback(.effect(pattern: 1, speed: 255))
        XCTAssertEqual(model.requestedPlayback, .effect(pattern: 16, speed: 75))
        fake.stateResult = true
        model.setSolidColor(red: 1, green: 2, blue: 3)
        XCTAssertTrue(model.replacePreset(named: "Effect"))
        XCTAssertNil(model.presets.first?.requested.playback)
        XCTAssertTrue(model.deletePreset(named: "Effect"))
        XCTAssertTrue(model.presets.isEmpty)
        XCTAssertFalse(model.deletePreset(named: "Effect"))
    }

    func testLightingControlPagesResolveFromTheAppCatalog() {
        XCTAssertEqual(LightingControlPage.allCases.map(\.title), ["Color", "Effects", "Music"])
    }

    func testLightingPatternNamesKeepEveryWireIDAvailable() {
        let groups = LightingPatternCatalog.groups
        XCTAssertEqual(groups.flatMap(\.ids).sorted(), Array(0...227))
        XCTAssertEqual(groups.first?.name, "Basic")
        XCTAssertEqual(groups.first?.ids.prefix(3), [1, 2, 212])
        XCTAssertEqual(groups.first(where: { $0.name == "Curtain" })?.ids, Array(57...76))
        for id in 1...212 {
            XCTAssertFalse(LightingPatternCatalog.name(for: id).isEmpty)
            XCTAssertFalse(LightingPatternCatalog.name(for: id).contains("Unmapped"))
        }
        XCTAssertEqual(LightingPatternCatalog.name(for: 1), "Magic Forward")
        XCTAssertEqual(LightingPatternCatalog.name(for: 16), "6-Color to Cyan Back")
        XCTAssertEqual(LightingPatternCatalog.name(for: 75), "White Close")
        XCTAssertEqual(LightingPatternCatalog.name(for: 115), "Green-Dot in Red Running")
        XCTAssertEqual(LightingPatternCatalog.name(for: 169), "Green-Dot in Red Running")
        XCTAssertEqual(LightingPatternCatalog.name(for: 212), "7-Color Energy")
        for id in [0] + Array(213...227) {
            XCTAssertFalse(LightingPatternCatalog.name(for: id).isEmpty)
            XCTAssertFalse(LightingPatternCatalog.name(for: id).contains("Unmapped"))
        }
        XCTAssertEqual(LightingPatternCatalog.name(for: 0), "Auto Play")
        XCTAssertEqual(LightingPatternCatalog.name(for: 213), "Fade 73")
        XCTAssertEqual(LightingPatternCatalog.name(for: 220), "Music Flow Flash")
        XCTAssertEqual(LightingPatternCatalog.name(for: 221), "Music Flash")
        XCTAssertEqual(LightingPatternCatalog.name(for: 227), "Music Pulse 2")
        for id in [255, -1] {
            XCTAssertEqual(LightingPatternCatalog.name(for: id), "Unmapped effect \(id)")
        }
    }

    @MainActor
    func testLightingSpeedChangesDoNotRestartOrPowerOnAnEffect() throws {
        let suiteName = "CutoutAppRouteTests.effectSpeed"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.setEffectSpeed(0)
        XCTAssertTrue(fake.speedRequests.isEmpty)
        model.setPlayback(.effect(pattern: 16, speed: 128))
        model.markConfirmed()
        model.setPower(false)
        let batches = fake.stateRequests.count
        for speed: UInt8 in [0, 255] {
            model.setEffectSpeed(speed)
            XCTAssertEqual(model.requestedPlayback, .effect(pattern: 16, speed: speed))
            XCTAssertEqual(persistence.requestedState?.playback, .effect(pattern: 16, speed: speed))
        }
        XCTAssertEqual(fake.speedRequests, [0, 255])
        XCTAssertEqual(fake.stateRequests.count, batches)
        XCTAssertEqual(fake.powerRequests, [false])
        XCTAssertFalse(model.requestedPowerOn)
        fake.speedResult = false
        model.setEffectSpeed(100)
        XCTAssertEqual(model.requestedPlayback, .effect(pattern: 16, speed: 255))
        XCTAssertNotNil(model.controlError)
        model.setPlayback(.music(effect: 1, sensitivity: 50))
        model.setEffectSpeed(0)
        XCTAssertEqual(fake.speedRequests, [0, 255, 100])
    }

    @MainActor
    func testLightingScheduleDoesNotChangePlaybackOrSaveOnOpening() throws {
        let suiteName = "CutoutAppRouteTests.lightingSchedule"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        XCTAssertTrue(fake.scheduleRequests.isEmpty)
        let schedule = MobileMelkScheduleDto(powerOn: false, hour: 23, minute: 15, days: 31, enabled: true)
        XCTAssertTrue(model.setSchedule(schedule))
        XCTAssertEqual(fake.scheduleRequests, [schedule])
        XCTAssertEqual(model.commandStatus, .requested)
        XCTAssertEqual(model.requestedPlayback, .solid)
        XCTAssertTrue(fake.stateRequests.isEmpty)
    }

    @MainActor
    func testPartialCommandConfirmationMergesOnlyConfirmedField() throws {
        let suiteName = "CutoutAppRouteTests.partialConfirmation"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: identifier))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.setPlayback(.effect(pattern: 16, speed: 128))
        model.markConfirmed()
        let confirmedState = try XCTUnwrap(persistence.confirmedState)
        persistence.setRestoreEnabled(true)
        XCTAssertNotNil(persistence.restoreCandidate())

        model.setPower(false)
        model.markConfirmed()

        let powerConfirmed = try XCTUnwrap(persistence.confirmedState)
        XCTAssertFalse(powerConfirmed.powerOn)
        XCTAssertEqual(powerConfirmed.red, confirmedState.red)
        XCTAssertEqual(powerConfirmed.green, confirmedState.green)
        XCTAssertEqual(powerConfirmed.blue, confirmedState.blue)
        XCTAssertEqual(powerConfirmed.brightness, confirmedState.brightness)
        XCTAssertNotNil(persistence.restoreCandidate())

        let schedule = MobileMelkScheduleDto(powerOn: false, hour: 23, minute: 15, days: 31, enabled: true)
        XCTAssertTrue(model.setSchedule(schedule))
        model.markConfirmed()

        XCTAssertEqual(model.commandStatus, .confirmed)
        XCTAssertEqual(persistence.restoreCandidate()?.requestedState, powerConfirmed)
        XCTAssertEqual(persistence.confirmedState, powerConfirmed)

        XCTAssertTrue(model.setSchedule(schedule))
        model.markUnconfirmed()
        XCTAssertEqual(persistence.confirmation, .confirmed)
        XCTAssertEqual(persistence.lastScheduleConfirmation, .unconfirmed)
        XCTAssertEqual(persistence.restoreCandidate()?.requestedState, powerConfirmed)
        model.setPlayback(.effect(pattern: 212, speed: 0))
        XCTAssertEqual(fake.stateRequests.last?.playback, .effect(pattern: 212, speed: 0))
    }

    @MainActor
    func testFirstSolidColorConfirmationRemainsUnconfirmedWithoutCompleteBaseline() throws {
        let suiteName = "CutoutAppRouteTests.firstSolidBaseline"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: identifier))
        persistence.setRestoreEnabled(true)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)

        model.setSolidColor(red: 12, green: 34, blue: 56)

        XCTAssertTrue(fake.stateRequests.isEmpty)
        XCTAssertEqual(fake.colorRequests, ["12,34,56"])
        model.markConfirmed()
        XCTAssertEqual(persistence.restoreCandidate()?.requestedState, persistence.requestedState)
        XCTAssertNil(persistence.confirmedState)
    }

    @MainActor
    func testLightingModelPreservesUnconfirmedRequestedStateAcrossRestart() throws {
        let suiteName = "CutoutAppRouteTests.restartConfirmation"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: identifier))
        let baseline = MobileMelkLightingRestoreStateDto(
            powerOn: true,
            red: 10,
            green: 20,
            blue: 30,
            brightness: 50
        )
        try persistence.confirm(baseline)
        persistence.setRestoreEnabled(true)

        var requested = baseline
        requested.brightness = 80
        try persistence.updateRequestedState(requested)

        let restartedPersistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertEqual(restartedPersistence.requestedState, requested)
        XCTAssertEqual(restartedPersistence.confirmedState, baseline)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: restartedPersistence)
        XCTAssertTrue(model.setPower(false))
        model.markConfirmed()

        XCTAssertEqual(restartedPersistence.restoreCandidate()?.requestedState, restartedPersistence.requestedState)
        XCTAssertEqual(restartedPersistence.confirmation, .unknown)
    }

    @MainActor
    func testLightingRouteModelPublishesCandidatesUntilExplicitSelection() async throws {
        let suiteName = "CutoutAppRouteTests.lightingCandidates"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let fake = TestLightingSession()
        let model = LightingRouteModel(
            session: fake,
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )
        model.start()

        let farther = MelkLightingPeripheralCandidate(
            name: "MELK-OC21 6A",
            platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
            rssi: -70
        )
        let nearer = MelkLightingPeripheralCandidate(
            name: "MELK-OC21 6B",
            platformIdentifier: "B1B2C3D4-E5F6-4789-ABCD-0123456789AB",
            rssi: -40
        )
        fake.emitCandidate(farther)
        fake.emitCandidate(nearer)
        await Task.yield()

        XCTAssertEqual(model.candidates, [nearer, farther])
        XCTAssertTrue(model.peripheralIdentifier == nil)
        model.selectCandidate(nearer)
        XCTAssertEqual(fake.candidateSelections, [nearer.id])

        fake.emitCandidateRemoved(farther.id)
        await Task.yield()
        XCTAssertEqual(model.candidates, [nearer])
    }

    @MainActor
    func testRestoreToggleCannotBeEnabledBeforeAnAccessoryExists() throws {
        let suiteName = "CutoutAppRouteTests.restoreBeforePairing"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let model = LightingRouteModel(
            session: TestLightingSession(),
            persistence: LightingAccessoryPersistence(defaults: defaults)
        )

        XCTAssertFalse(model.canEditMetadata)
        model.setRestoreEnabled(true)

        XCTAssertFalse(model.restoreEnabled)
    }

    @MainActor
    func testRouteDoesNotPersistConfirmationWhenRustRejectsAnUndrainedBatch() throws {
        let suiteName = "CutoutAppRouteTests.earlyConfirmation"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"))
        let fake = TestLightingSession()
        fake.confirmationResult = false
        let model = LightingRouteModel(session: fake, persistence: persistence)

        model.setPlayback(.effect(pattern: 16, speed: 50))
        model.markConfirmed()

        XCTAssertEqual(model.commandStatus, .requested)
        XCTAssertNil(persistence.confirmedState)
        XCTAssertNotEqual(persistence.confirmation, .confirmed)
    }

    @MainActor
    func testLightingRouteModelConsumesTypedIdentityEvents() async throws {
        let suiteName = "CutoutAppRouteTests.lightingIdentity"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.start()

        fake.emitIdentity(
            MelkLightingPeripheralIdentity(
                name: "MELK-OC21 6A",
                platformIdentifier: "A1B2C3D4-E5F6-4789-ABCD-0123456789AB",
                rssi: -40
            )
        )
        fake.emitRecord("candidate=MELK-OC21 6A id=legacy-melk rssi=-40")
        await Task.yield()

        XCTAssertEqual(model.peripheralName, "MELK-OC21 6A")
        XCTAssertEqual(model.peripheralIdentifier, "A1B2C3D4-E5F6-4789-ABCD-0123456789AB")
    }
    @MainActor
    func testLightingPairsWithCurrentVehicleAndRecallsItAfterSwitching() async throws {
        let suiteName = "CutoutAppRouteTests.lightingVehicle.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.selectVehicle("aero")
        model.start()
        fake.emitIdentity(
            MelkLightingPeripheralIdentity(
                name: "aero lights", platformIdentifier: "11111111-1111-1111-1111-111111111111", rssi: -40))
        fake.emitState(.ready)
        await Task.yield()
        await Task.yield()
        XCTAssertEqual(model.vehicleIdentifier, "aero")
        model.saveAccessoryName("aero lights")
        model.selectVehicle("pev")
        XCTAssertNil(model.accessoryAlias)
        XCTAssertNil(fake.startCalls.last!)
        model.selectVehicle("aero")
        XCTAssertEqual(fake.startCalls.last!, "11111111-1111-1111-1111-111111111111")
        XCTAssertEqual(model.accessoryAlias, "aero lights")
        XCTAssertEqual(fake.stopCalls, 2)
    }

    @MainActor
    func testLightingRestoresSavedRequestOncePerConnectionAfterRestart() async throws {
        let suiteName = "CutoutAppRouteTests.restoreRequest.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        let state = MobileMelkLightingRestoreStateDto(
            powerOn: true, red: 12, green: 34, blue: 56, brightness: 42,
            playback: .effect(pattern: 16, speed: 80))
        let original = LightingAccessoryPersistence(defaults: defaults)
        original.selectVehicle("aero")
        XCTAssertTrue(original.ensureRecord(platformIdentifier: identifier))
        try original.updateRequestedState(state)
        original.setRestoreEnabled(true)

        let reopened = LightingAccessoryPersistence(defaults: defaults)
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: reopened)
        model.selectVehicle("aero")
        fake.emitIdentity(MelkLightingPeripheralIdentity(name: "lights", platformIdentifier: identifier, rssi: -40))
        fake.emitState(.ready)
        await Task.yield()
        await Task.yield()
        XCTAssertEqual(fake.stateRequests, [state])
        XCTAssertEqual(reopened.confirmation, .unknown)
        XCTAssertNil(reopened.confirmedState)

        fake.emitState(.ready)
        await Task.yield()
        XCTAssertEqual(fake.stateRequests, [state])
        fake.emitState(.retrying(attempt: 1, delayMilliseconds: 250))
        fake.emitState(.ready)
        await Task.yield()
        await Task.yield()
        XCTAssertEqual(fake.stateRequests, [state, state])
        XCTAssertNotEqual(reopened.confirmation, .confirmed)
        XCTAssertNil(reopened.confirmedState)
    }

    @MainActor
    func testLightingPreviewLeavesEffectModeAndVehicleSwitchResetsRouteState() throws {
        let suiteName = "CutoutAppRouteTests.previewAndSwitch.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let identifier = "A1B2C3D4-E5F6-4789-ABCD-0123456789AB"
        let persistence = LightingAccessoryPersistence(defaults: defaults)
        persistence.selectVehicle("aero")
        XCTAssertTrue(persistence.ensureRecord(platformIdentifier: identifier))
        let fake = TestLightingSession()
        let model = LightingRouteModel(session: fake, persistence: persistence)
        model.selectVehicle("aero")
        model.setPlayback(.effect(pattern: 16, speed: 80))
        model.previewSolidColor(red: 12, green: 34, blue: 56)

        XCTAssertEqual(fake.stateRequests.last?.playback, .solid)
        XCTAssertEqual(model.requestedPlayback, .solid)
        XCTAssertEqual(model.requestedRed, 12)
        XCTAssertEqual(model.requestedGreen, 34)
        XCTAssertEqual(model.requestedBlue, 56)
        XCTAssertEqual(model.commandStatus, .requested)
        XCTAssertEqual(persistence.requestedState?.playback, .effect(pattern: 16, speed: 80))

        model.markUnconfirmed()
        XCTAssertEqual(model.commandStatus, .unconfirmed)

        model.selectVehicle("pev")
        XCTAssertEqual(model.commandStatus, .idle)
        XCTAssertEqual(model.requestedPlayback, .solid)
    }

    @MainActor
    func testMusicRouteUsesNativeNavigationBar() {
        XCTAssertTrue(ContentView.usesNativeNavigationBar(.music))
        XCTAssertTrue(ContentView.usesNativeNavigationBar(.capture))
        XCTAssertFalse(ContentView.usesNativeNavigationBar(.more))
    }

    @MainActor
    func testMoreToolsVehicleSubtitleShowsOnlyConnectedVehicleOrNoVehicleConnected() {
        let noVehicle = localizedAppText("more.vehicle.none")
        XCTAssertEqual(noVehicle, "No vehicle connected")

        let selection = ConnectionSelection(
            platformIdentifier: "wheel-1",
            title: "  Leaperkim Patton  ",
            route: .electricUnicycle
        )
        let retry = SessionConnectionRetry(
            platformIdentifier: selection.platformIdentifier,
            attempt: 1,
            deadline: MonotonicMilliseconds(0),
            failure: .connectFailed("timed out")
        )
        let disconnectedStates: [ConnectionState] = [
            .picker,
            .identified(selection),
            .connecting(selection, phase: .discoveringServices),
            .retrying(selection, retry: retry),
            .failed(selection, .connectFailed("timed out")),
        ]
        for state in disconnectedStates {
            XCTAssertEqual(
                MoreToolsView.vehicleSubtitle(connectionState: state, nickname: { _ in "My Wheel" }),
                noVehicle
            )
        }

        XCTAssertEqual(
            MoreToolsView.vehicleSubtitle(connectionState: .connected(selection), nickname: { _ in "  My Wheel  " }),
            "My Wheel"
        )
        XCTAssertEqual(
            MoreToolsView.vehicleSubtitle(connectionState: .connected(selection), nickname: { _ in "   " }),
            "Leaperkim Patton"
        )
        XCTAssertEqual(
            MoreToolsView.vehicleSubtitle(connectionState: .connected(selection), nickname: { _ in nil }),
            "Leaperkim Patton"
        )

        let blankSelection = ConnectionSelection(
            platformIdentifier: "wheel-2",
            title: "   ",
            route: .electricUnicycle
        )
        XCTAssertEqual(
            MoreToolsView.vehicleSubtitle(connectionState: .connected(blankSelection), nickname: { _ in nil }),
            noVehicle
        )
    }

}

private final class ObservationFlag: @unchecked Sendable {
    var value = false
}

private final class TestLightingSession: MelkLightingPeripheralSessionProtocol {
    var commandStatus: MelkLightingCommandStatus = .idle
    var onIdentity: ((MelkLightingPeripheralIdentity) -> Void)?
    var onStateChange: ((MelkLightingPeripheralState) -> Void)?
    var onNotification: ((Data) -> Void)?
    var onRecord: ((String) -> Void)?
    var onCandidate: ((MelkLightingPeripheralCandidate) -> Void)?
    var onCandidateRemoved: ((String) -> Void)?
    var startCalls: [String?] = []
    var stopCalls = 0
    var candidateSelections: [String] = []
    var speedRequests: [UInt8] = []
    var speedResult = true
    var stateResult = true
    var stateRequests: [MobileMelkLightingRestoreStateDto] = []
    var scheduleRequests: [MobileMelkScheduleDto] = []
    var powerResult = true
    var colorResult = true
    var confirmationResult = true
    var brightnessResult = true
    var powerRequests: [Bool] = []
    var colorRequests: [String] = []
    var brightnessRequests: [UInt8] = []

    func start(preferredPlatformIdentifier: String?) {
        startCalls.append(preferredPlatformIdentifier)
    }

    func stop() {
        stopCalls += 1
    }

    func selectCandidate(platformIdentifier: String) {
        candidateSelections.append(platformIdentifier)
    }

    func setPower(_ on: Bool) -> Bool {
        powerRequests.append(on)
        return powerResult
    }

    func setSolidColor(red: UInt8, green: UInt8, blue: UInt8) -> Bool {
        colorRequests.append("\(red),\(green),\(blue)")
        return colorResult
    }

    func setBrightness(_ percentage: UInt8) throws -> Bool {
        brightnessRequests.append(percentage)
        return brightnessResult
    }

    func setEffectSpeed(_ speed: UInt8) -> Bool {
        speedRequests.append(speed)
        return speedResult
    }

    func applyState(_ state: MobileMelkLightingRestoreStateDto) throws -> Bool {
        stateRequests.append(state)
        return stateResult
    }

    func setSchedule(_ schedule: MobileMelkScheduleDto, clock: MobileMelkClockDto) throws -> Bool {
        scheduleRequests.append(schedule)
        return stateResult
    }

    func markLastCommandConfirmed() -> Bool { confirmationResult }
    func markLastCommandUnconfirmed() {}

    func emitIdentity(_ identity: MelkLightingPeripheralIdentity) {
        onIdentity?(identity)
    }

    func emitRecord(_ record: String) {
        onRecord?(record)
    }

    func emitNotification(_ data: Data) {
        onNotification?(data)
    }

    func emitState(_ state: MelkLightingPeripheralState) {
        onStateChange?(state)
    }

    func emitCandidate(_ candidate: MelkLightingPeripheralCandidate) {
        onCandidate?(candidate)
    }

    func emitCandidateRemoved(_ identifier: String) {
        onCandidateRemoved?(identifier)
    }
}
