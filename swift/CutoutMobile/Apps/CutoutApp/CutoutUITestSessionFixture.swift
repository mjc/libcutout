import CutoutMobile
import CutoutMobileFFI
import Foundation

#if DEBUG
    // Only fixtures synthesize history from separate fake queries. The app requires
    // a complete Rust snapshot and a complete Rust-selected detail bundle.
    protocol FixtureRideHistoryQuerying: RideHistoryQuerying {
        func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto?
        func storedHistoryRide(
            rideID: String,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideMapHistorySummaryDto?
        func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto
        func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto]
        func storedPointsAfter(
            rideId: String,
            afterCursor: UInt64?,
            limit: UInt32
        ) throws -> MobileRideMapPointBatchDto
        func projectRideDetailTimeline(
            rideID: String,
            maxPoints: UInt32
        ) throws -> MobileProjectedRideDetailTimelineDto
        func projectRideDetailMeasurements(
            rideID: String
        ) throws -> MobileRideMeasurementsDto?
        func rideHistoryRollup(
            period: MobileRideHistoryPeriodDto,
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryRollupDto
        func rideHistoryAnalytics(
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryAnalyticsDto
    }

    extension FixtureRideHistoryQuerying {
        func storedHistorySnapshot(ticket: MobileHistoryQueryTicketDto) throws -> RideHistoryRefreshSnapshot {
            let filter = ticket.filter
            let nowWallClockMs = ticket.nowWallClockMs
            var page = try storedHistoryPage(cursor: nil, limit: ticket.limit, filter: filter)
            if let id = ticket.requestedRideId ?? ticket.selectionToPreserve ?? ticket.previewToPreserve,
                !page.summaries.contains(where: { $0.rideID == id })
            {
                let extra =
                    try ticket.requestedRideId == nil
                    ? storedHistoryRide(rideID: id, filter: filter)
                    : storedHistoryRide(rideID: id)
                if let extra {
                    let rows = (page.summaries + [extra]).sorted { $0.createdAtMilliseconds > $1.createdAtMilliseconds }
                    page = MobileRideMapHistoryPageDto(summaries: rows, nextCursor: page.nextCursor)
                }
            }
            let rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto] = [
                .last7Days: try rideHistoryRollup(period: .last7Days, nowWallClockMs: nowWallClockMs, filter: filter),
                .last30Days: try rideHistoryRollup(period: .last30Days, nowWallClockMs: nowWallClockMs, filter: filter),
                .allTime: try rideHistoryRollup(period: .allTime, nowWallClockMs: nowWallClockMs, filter: filter),
            ]
            return RideHistoryRefreshSnapshot(
                page: page,
                vehicles: try storedHistoryVehicleOptions(),
                rollups: rollups,
                analytics: try rideHistoryAnalytics(nowWallClockMs: nowWallClockMs, filter: filter)
            )
        }

        func storedPointsAfter(
            rideId: String,
            afterCursor: UInt64?,
            limit: UInt32
        ) throws -> MobileRideMapPointBatchDto {
            MobileRideMapPointBatchDto(points: [], nextCursor: nil, hasMore: false)
        }

        func projectRideDetailTimeline(
            rideID: String,
            maxPoints: UInt32
        ) throws -> MobileProjectedRideDetailTimelineDto {
            MobileProjectedRideDetailTimelineDto(
                timeline: MobileRideDetailTimelineDto(
                    points: [],
                    totalDurationMs: 0,
                    gapCount: 0,
                    gapThresholdMs: 5_000
                ),
                originWallClockMs: 0,
                aggregates: MobileRideDetailTelemetryAggregatesDto(
                    maxSpeedMmPerS: nil,
                    averageSpeedMmPerS: nil,
                    maxPwmPermille: nil,
                    peakPwmHeldMs: nil,
                    elevationGainMm: nil,
                    elevationLossMm: nil,
                    maxTemperatureMc: nil,
                    batteryStartPercent: nil,
                    batteryEndPercent: nil,
                    batteryUsedPercent: nil,
                    maxPitchMillidegrees: nil,
                    maxAccelMilliG: nil,
                    cruiseSharePermille: 0,
                    fastSharePermille: 0,
                    sendSharePermille: 0,
                    unknownSharePermille: 0
                )
            )
        }

        func rideHistoryRollup(
            period: MobileRideHistoryPeriodDto,
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryRollupDto {
            MobileRideHistoryRollupDto(
                rideCount: 0,
                totalDistanceMm: 0,
                totalDurationMs: 0,
                longestRideMm: nil,
                peakSpeedMmPerS: nil,
                averageSpeedMmPerS: nil
            )
        }

        func rideHistoryAnalytics(
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryAnalyticsDto {
            _ = (nowWallClockMs, filter)
            return MobileRideHistoryAnalyticsDto(
                weeklyBuckets: [],
                personalRecords: MobileRideHistoryPersonalRecordsDto(
                    longestRideId: nil,
                    longestRideMm: nil,
                    fastestRideId: nil,
                    fastestSpeedMmPerS: nil,
                    mostClimbRideId: nil,
                    mostClimbMm: nil
                )
            )
        }

        func projectRouteThumbnails(
            rideIDs: [String],
            maxPointsPerRide: UInt32
        ) throws -> [String: [MobileRouteThumbnailPointDto]] {
            _ = (rideIDs, maxPointsPerRide)
            return [:]
        }

        func projectRideDetailMeasurements(
            rideID: String
        ) throws -> MobileRideMeasurementsDto? {
            _ = rideID
            return nil
        }

        func loadSelectedDetailBundle(
            rideID: String,
            routeBudget: UInt32,
            timelineMaxPoints: UInt32,
            cancellation: MobileRideMapProjectionCancellation?
        ) async throws -> MobileRideMapSelectedDetailBundle {
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            let projection = try projectStoredPoints(
                rideID: rideID,
                budget: routeBudget,
                viewport: nil,
                privacy: .precise,
                cancellation: cancellation
            )
            let musicEvents: [MobileMusicRideEventDto]
            let musicState: MobileMusicHistoryStateDto?
            let musicError: MobileRideMapError?
            do {
                let storedHistory = try await storedMusicHistoryAsync(rideID: rideID)
                musicEvents = storedHistory.events
                musicState = storedHistory.historyState
                musicError = nil
            } catch {
                if Task.isCancelled
                    || cancellation?.isCancelled == true
                    || error is CancellationError
                    || (error as? MobileRideMapError) == .cancelled
                {
                    throw MobileRideMapError.cancelled
                }
                musicEvents = []
                musicState = nil
                musicError = (error as? MobileRideMapError) ?? .storageError(String(describing: error))
            }
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            let projectedTimeline = try projectRideDetailTimeline(
                rideID: rideID,
                maxPoints: timelineMaxPoints
            )
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            let projectedMeasurements = try projectRideDetailMeasurements(rideID: rideID)
            return MobileRideMapSelectedDetailBundle(
                ride: nil,
                route: projection,
                projectedTimeline: projectedTimeline,
                measurements: projectedMeasurements,
                musicEvents: musicEvents,
                musicState: musicState,
                musicError: musicError
            )
        }
    }

    enum CutoutUITestSessionFixture: Equatable {
        case unknownDevice
        case unknownDeviceFinishFailure
        case rideMapStorageUnavailable
        case probeDevice
        case probeTimeout
        case probeMalformedResponse
        case probeConflictingEvidence
        case probeUnsupported
        case bluetoothUnavailable
        case bluetoothPermissionDenied
        case vesc
        case eskate
        case populatedEskate
        case dynamicVesc
        case warningVesc(VescRideWarning)
        case stopVesc(VescRideStopReason)
        case operatingModeVesc(VescRideOperatingMode)
        case pendingVesc
        case staleVesc
        case failedVesc
        case reconnectingVesc
        case bluetoothLossVesc
        case connectingVesc
        case euc
        case dynamicEuc
        case staleEuc
        case reconnectingEuc
        case connectingEuc
        case eucOverview
        case eucNoBms
        case eucUnknownTopology
        case autoVescLiveActivity
        case autoDynamicVescLiveActivity
        case autoCriticalVescLiveActivity
        case autoUnavailableVescLiveActivity
        case autoStaleVescLiveActivity

        init?(value: String?) {
            switch value {
            case "unknown-device": self = .unknownDevice
            case "unknown-device-finish-failure": self = .unknownDeviceFinishFailure
            case "ride-map-storage-unavailable": self = .rideMapStorageUnavailable
            case "probe-device": self = .probeDevice
            case "probe-timeout": self = .probeTimeout
            case "probe-malformed": self = .probeMalformedResponse
            case "probe-conflict": self = .probeConflictingEvidence
            case "probe-unsupported": self = .probeUnsupported
            case "bluetooth-unavailable": self = .bluetoothUnavailable
            case "bluetooth-permission-denied": self = .bluetoothPermissionDenied
            case "vesc": self = .vesc
            case "eskate", "eskate-populated":
                #if targetEnvironment(simulator)
                    self = value == "eskate-populated" ? .populatedEskate : .eskate
                #else
                    return nil
                #endif
            case "vesc-dynamic": self = .dynamicVesc
            case "vesc-low-voltage": self = .warningVesc(.lowVoltage)
            case "vesc-high-voltage": self = .warningVesc(.highVoltage)
            case "vesc-mosfet-temperature": self = .warningVesc(.mosfetTemperature)
            case "vesc-motor-temperature": self = .warningVesc(.motorTemperature)
            case "vesc-current": self = .warningVesc(.current)
            case "vesc-duty-pushback": self = .warningVesc(.dutyPushback)
            case "vesc-temperature-pushback": self = .warningVesc(.temperaturePushback)
            case "vesc-wheelslip": self = .warningVesc(.wheelslip)
            case "vesc-sensors": self = .warningVesc(.sensors)
            case "vesc-low-battery": self = .warningVesc(.lowBattery)
            case "vesc-error": self = .warningVesc(.error)
            case "vesc-pitch-stop": self = .stopVesc(.pitch)
            case "vesc-roll-stop": self = .stopVesc(.roll)
            case "vesc-switch-half-stop": self = .stopVesc(.switchHalf)
            case "vesc-switch-full-stop": self = .stopVesc(.switchFull)
            case "vesc-reverse-stop": self = .stopVesc(.reverse)
            case "vesc-quick-stop": self = .stopVesc(.quickStop)
            case "vesc-handtest": self = .operatingModeVesc(.handtest)
            case "vesc-darkride": self = .operatingModeVesc(.darkride)
            case "vesc-flywheel": self = .operatingModeVesc(.flywheel)
            case "vesc-pending": self = .pendingVesc
            case "vesc-stale": self = .staleVesc
            case "vesc-failure": self = .failedVesc
            case "vesc-reconnect": self = .reconnectingVesc
            case "vesc-bluetooth-loss": self = .bluetoothLossVesc
            case "vesc-connecting": self = .connectingVesc
            case "euc": self = .euc
            case "euc-dynamic": self = .dynamicEuc
            case "euc-stale": self = .staleEuc
            case "euc-reconnect": self = .reconnectingEuc
            case "euc-connecting": self = .connectingEuc
            case "euc-overview": self = .eucOverview
            case "euc-no-bms": self = .eucNoBms
            case "euc-unknown-topology": self = .eucUnknownTopology
            case "vesc-live-activity-auto": self = .autoVescLiveActivity
            case "vesc-live-activity-dynamic-auto": self = .autoDynamicVescLiveActivity
            case "vesc-live-activity-critical-auto": self = .autoCriticalVescLiveActivity
            case "vesc-live-activity-unavailable-auto": self = .autoUnavailableVescLiveActivity
            case "vesc-live-activity-stale-auto": self = .autoStaleVescLiveActivity
            default: return nil
            }
        }

        init?(arguments: [String]) {
            guard let value = Self.standardLaunchArgumentValue(arguments), let fixture = Self(value: value) else {
                return nil
            }
            self = fixture
        }

        static func resolve(
            environmentValue: String? = nil,
            persistedValue: String?,
            arguments: [String]
        ) -> Self? {
            Self(value: environmentValue)
                ?? Self(arguments: arguments)
                ?? Self(value: persistedValue)
        }

        private static func standardLaunchArgumentValue(_ arguments: [String]) -> String? {
            guard let keyIndex = arguments.firstIndex(of: "-CUTOUT_UI_TEST_FIXTURE") else { return nil }
            let valueIndex = arguments.index(after: keyIndex)
            guard valueIndex < arguments.endIndex else { return nil }
            return arguments[valueIndex]
        }

        var candidate: DevicePickerDiscoveryCandidate {
            switch self {
            case .unknownDevice, .unknownDeviceFinishFailure, .rideMapStorageUnavailable:
                DevicePickerDiscoveryCandidate(
                    platformIdentifier: "ui-test-unknown-device",
                    displayName: "Unknown BLE device",
                    productCategory: "Unknown personal electric vehicle",
                    evidence: "UI test fixture",
                    detail: "Deterministic record-only capture device",
                    support: .unknownRecordable(disabledReason: "Unknown device fixture"),
                    symbolName: "questionmark.circle"
                )
            case .probeDevice, .probeTimeout, .probeMalformedResponse, .probeConflictingEvidence, .probeUnsupported:
                DevicePickerDiscoveryCandidate(
                    platformIdentifier: "ui-test-probe",
                    displayName: "Unknown EUC",
                    productCategory: "Electric unicycle",
                    evidence: "UI test fixture",
                    detail: "Deterministic identification probe device",
                    support: .probeRecommended(disabledReason: "Identity probe required"),
                    symbolName: "magnifyingglass"
                )
            case .euc, .dynamicEuc, .staleEuc, .reconnectingEuc, .connectingEuc, .eucOverview, .eucNoBms,
                .eucUnknownTopology:
                DevicePickerDiscoveryCandidate(
                    platformIdentifier: "ui-test-euc",
                    displayName: eucCandidateDisplayName,
                    productCategory: "Electric unicycle",
                    evidence: "UI test fixture",
                    detail: "Deterministic accessibility test device",
                    support: .supported(
                        connectionRoute: .electricUnicycle,
                        electricUnicycleModel: .aero
                    ),
                    symbolName: "circle.hexagongrid.circle"
                )
            case .eskate, .populatedEskate:
                DevicePickerDiscoveryCandidate(
                    platformIdentifier: "ui-test-standard-vesc-eskate",
                    displayName: "Workshop board",
                    productCategory: "VESC controller",
                    evidence: "UI test fixture",
                    detail: "Standard VESC telemetry; physical type requires a user choice",
                    support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
                    symbolName: "questionmark.circle",
                    protocolFamily: .vesc
                )
            case .bluetoothUnavailable, .bluetoothPermissionDenied, .vesc, .dynamicVesc, .warningVesc, .stopVesc,
                .operatingModeVesc, .pendingVesc, .staleVesc, .failedVesc, .reconnectingVesc, .bluetoothLossVesc,
                .connectingVesc, .autoVescLiveActivity, .autoDynamicVescLiveActivity, .autoCriticalVescLiveActivity,
                .autoUnavailableVescLiveActivity, .autoStaleVescLiveActivity:
                DevicePickerDiscoveryCandidate(
                    platformIdentifier: "ui-test-vesc",
                    displayName: "Refloat VESC",
                    productCategory: "VESC Onewheel",
                    evidence: "UI test fixture",
                    detail: "Deterministic accessibility test device",
                    support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
                    symbolName: "circle.hexagongrid.circle",
                    protocolFamily: .vesc
                )
            }
        }

        private var eucCandidateDisplayName: String {
            #if os(iOS) && targetEnvironment(simulator)
                CutoutWebsiteScreenshotFixture.screen == nil ? "Test EUC" : "NOSFET Aero"
            #else
                "Test EUC"
            #endif
        }

        var startsLive: Bool {
            self == .autoVescLiveActivity
                || self == .autoDynamicVescLiveActivity
                || self == .autoCriticalVescLiveActivity
                || self == .autoUnavailableVescLiveActivity
                || self == .autoStaleVescLiveActivity
        }

        func makeLiveActivityManager() -> any LiveActivityRideLifecycleManaging {
            // Ordinary fixtures must not leave system activities that relaunch the
            // app in the background on the next Simulator boot.
            if startsLive { return LiveActivityRideActivityKitManager() }
            return CutoutUITestLiveActivityManager()
        }
        var initialBluetoothState: CutoutSessionTestInitialBluetoothState {
            switch self {
            case .bluetoothUnavailable: .unavailable
            case .bluetoothPermissionDenied: .permissionDenied
            default: .scanning
            }
        }
        var failsConnection: Bool { self == .failedVesc }
        var identificationProbeFailure: IdentificationProbeFailure? {
            switch self {
            case .probeTimeout: .timedOut
            case .probeMalformedResponse: .malformedResponse
            case .probeConflictingEvidence: .conflictingEvidence
            case .probeUnsupported: .unsupported
            default: nil
            }
        }
        var detectedSupport: DevicePickerCandidateSupport? {
            switch self {
            case .probeDevice, .probeTimeout, .probeMalformedResponse, .probeConflictingEvidence, .probeUnsupported:
                .supported(connectionRoute: .electricUnicycle, electricUnicycleModel: .aero)
            default:
                nil
            }
        }
        var reconnectsAfterFirstLive: Bool { self == .reconnectingVesc || self == .reconnectingEuc }
        var emitsPendingTelemetry: Bool {
            self == .pendingVesc || self == .autoUnavailableVescLiveActivity
        }
        var emitsStaleTelemetry: Bool {
            self == .staleVesc || self == .staleEuc || self == .autoStaleVescLiveActivity
        }
        var flushCaptureSucceeds: Bool { self != .unknownDeviceFinishFailure }
        var isEuc: Bool {
            self == .probeDevice
                || self == .probeTimeout
                || self == .probeMalformedResponse
                || self == .probeConflictingEvidence
                || self == .probeUnsupported
                || self == .euc
                || self == .dynamicEuc
                || self == .staleEuc
                || self == .reconnectingEuc
                || self == .connectingEuc
                || self == .eucOverview
                || self == .eucNoBms
                || self == .eucUnknownTopology
        }

        /// These fixtures explicitly represent Refloat; the standard e-skate fixture does not.
        var isRefloatVesc: Bool {
            switch self {
            case .vesc, .dynamicVesc, .warningVesc, .stopVesc, .operatingModeVesc, .pendingVesc,
                .staleVesc, .failedVesc, .reconnectingVesc, .bluetoothLossVesc, .connectingVesc,
                .autoVescLiveActivity, .autoDynamicVescLiveActivity, .autoCriticalVescLiveActivity,
                .autoUnavailableVescLiveActivity, .autoStaleVescLiveActivity:
                true
            default:
                false
            }
        }

        private var refreshesVescSafetyState: Bool {
            testVescWarning != nil || testVescStopReason != nil
        }

        private var testVescWarning: VescRideWarning? {
            switch self {
            case .warningVesc(let warning): warning
            case .stopVesc: VescRideWarning.none
            default: nil
            }
        }

        private var testVescStopReason: VescRideStopReason? {
            switch self {
            case .stopVesc(let stopReason): stopReason
            default: nil
            }
        }

        private var testVescOperatingMode: VescRideOperatingMode? {
            switch self {
            case .operatingModeVesc(let operatingMode): operatingMode
            default: nil
            }
        }

        private var testBmsSnapshot: BmsSnapshot? {
            switch self {
            case .euc: eucTestBmsSnapshot
            case .eucOverview: eucBmsOverviewSnapshot
            case .eucUnknownTopology: eucUnknownTopologyBmsSnapshot
            default: nil
            }
        }

        private var eucTestBmsSnapshot: BmsSnapshot? {
            #if os(iOS) && targetEnvironment(simulator)
                if CutoutWebsiteScreenshotFixture.screen == .eucMain { return nil }
            #endif
            return eucBmsSnapshot
        }

        /// Validated identity packets shared with the Rust device-session tests.
        private var protocolNotifications: [Data] {
            if isEuc {
                var frame = Data(repeating: 0, count: 42)
                frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
                frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
                #if os(iOS) && targetEnvironment(simulator)
                    if CutoutWebsiteScreenshotFixture.screen == .tune {
                        return [frame, Self.eucTuneSettingsReadback]
                    }
                #endif
                return [frame]
            }
            if isStandardVesc {
                // Ordinary firmware identity followed by an explicit non-Refloat app-info
                // response. The production Rust session derives Absent and requires a choice.
                return [
                    Self.vescFixtureFrame(
                        [157, 7, 0, 2] + Array("fixture".utf8) + [0] + Array("test".utf8) + [0]
                    ),
                    Self.vescFixtureFrame(
                        [36, 101, 0, 2, 0] + Array("No app".utf8) + Array(repeating: 0, count: 14)
                            + [0, 0, 0] + Array(repeating: 0, count: 33)
                    ),
                    // Ordinary COMM_GET_VALUES_SELECTIVE (50), mask 0x0000018f:
                    // TEMP_MOSFET, TEMP_MOTOR, AVG_CURRENT_MOTOR, AVG_CURRENT_INPUT,
                    // RPM, VOLTAGE_IN. Field order/scales follow vesc_codec::decode_values.
                    // 44 °C, 39 °C, 21 A motor, 12.4 A input, 10000 eRPM, 49.8 V.
                    // No duty, geometry, charge estimate, or balance-app fields are sent.
                    Self.vescFixtureFrame([
                        50, 0, 0, 1, 143,
                        1, 184, 1, 134,
                        0, 0, 8, 52, 0, 0, 4, 216,
                        0, 0, 39, 16, 1, 242,
                    ]),
                    // Complete the initial motor and app reads. Unknown signatures leave
                    // the drivetrain and settings unavailable without holding the write slot.
                    Self.vescFixtureFrame([14, 0x12, 0x34, 0x56, 0x78]),
                    Self.vescFixtureFrame([17, 0x12, 0x34, 0x56, 0x78]),
                ]
            }
            let firmware = Data([
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101,
                114, 104, 97, 115, 104, 0, 38, 208, 3,
            ])
            guard isRefloatVesc else { return [firmware] }
            // INFO v2 for Refloat 1.3.0, with a 1 kHz tick rate and no extra capabilities.
            // The live session replays this after its own query's native submission.
            let info = Self.vescFixtureFrame(
                [36, 101, 0, 2, 0] + Array("Refloat".utf8) + Array(repeating: 0, count: 13)
                    + [1, 3, 0] + Array(repeating: 0, count: 24)
                    + [0, 0, 3, 232] + Array(repeating: 0, count: 5)
            )
            return [firmware, info]
        }

        private static func vescFixtureFrame(_ payload: [UInt8]) -> Data {
            precondition(payload.count < 256)
            var crc: UInt16 = 0
            for byte in payload {
                crc ^= UInt16(byte) << 8
                for _ in 0..<8 { crc = crc & 0x8000 == 0 ? crc << 1 : (crc << 1) ^ 0x1021 }
            }
            return Data([2, UInt8(payload.count)] + payload + [UInt8(crc >> 8), UInt8(crc & 0xff), 3])
        }

        #if os(iOS) && targetEnvironment(simulator)
            /// Captured NOSFET Aero page-8 readback used by the documented protocol decoder test.
            /// It exercises the real settings parser and owner publication path for Tune screenshots.
            private static let eucTuneSettingsReadback = Data([
                0xdc, 0x5a, 0x5c, 0x47, 0x29, 0xf2, 0x00, 0x00, 0x00, 0x17, 0x00, 0x00,
                0xab, 0x6c, 0x00, 0x17, 0x00, 0x00, 0x0b, 0xe9, 0x04, 0x5a, 0x00, 0x00,
                0x02, 0x26, 0x02, 0x1c, 0xa8, 0xf6, 0x07, 0x80, 0x1b, 0x25, 0x00, 0x00,
                0x80, 0xc8, 0x00, 0x00, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x08, 0x00,
                0x00, 0x80, 0x32, 0x00, 0x36, 0x4f, 0x37, 0x1e, 0x00, 0x00, 0x01, 0x00,
                0x80, 0x80, 0x28, 0x06, 0x2e, 0x79, 0x64, 0x80, 0x00, 0x80, 0x80, 0x15,
                0x40, 0xe2, 0x3a,
            ])
        #endif

        /// Synthetic geometry and pack facts let Rust derive instruments from the shared raw replay.
        var vescBoardProfile: VescBoardProfile? {
            guard self == .populatedEskate else { return nil }
            return VescBoardProfile(
                motorPolePairs: 7,
                gearRatioMilli: 1_000,
                wheelCircumference: Distance(value: 283),
                batteryType: .liIon,
                batteryCells: 13,
                batteryParallelCells: 1,
                batteryCellModel: .unknown,
                chargeProfile: nil,
                reportsBatteryCurrent: true
            )
        }

        private var isStandardVesc: Bool {
            self == .eskate || self == .populatedEskate
        }

        var testScript: CutoutSessionTestScript {
            let telemetryUpdate = refreshesVescSafetyState ? telemetry : dynamicTelemetryUpdate
            let notifications = protocolNotifications
            return CutoutSessionTestScript(
                candidate: candidate,
                telemetry: emitsPendingTelemetry || isStandardVesc ? nil : telemetry,
                protocolNotifications: notifications,
                // Application proof belongs to the live protocol owner, after LinkUp submits INFO.
                protocolDetectionNotifications: isRefloatVesc || isStandardVesc ? Array(notifications.prefix(1)) : nil,
                appliesProtocolNotificationSteps: isStandardVesc,
                protocolNotificationIntervalMilliseconds: isStandardVesc
                    || (isEuc && CommandLine.arguments.contains("-CUTOUT_UI_TEST_SETTINGS")) ? 500 : nil,
                telemetryUpdate: telemetryUpdate,
                telemetryUpdateDelayMilliseconds: telemetryUpdateDelayMilliseconds,
                bmsSnapshot: testBmsSnapshot,
                startsLive: startsLive,
                initialBluetoothState: initialBluetoothState,
                failsConnection: failsConnection,
                identificationProbeFailure: identificationProbeFailure,
                detectedSupport: detectedSupport,
                emitsLateLiveAfterFailure: failsConnection,
                reconnectsAfterFirstLive: reconnectsAfterFirstLive,
                reconnectAfterLiveMilliseconds: reconnectsAfterFirstLive ? 1_500 : 0,
                reconnectDelayMilliseconds: reconnectsAfterFirstLive ? 5_000 : 0,
                bluetoothLossAfterFirstLiveMilliseconds: self == .bluetoothLossVesc ? 1_500 : nil,
                emitsStaleTelemetry: emitsStaleTelemetry,
                flushCaptureSucceeds: flushCaptureSucceeds,
                connectionDelayMilliseconds: startsLive ? 0 : (failsConnection ? 3_000 : connectingDelayMilliseconds)
            )
        }

        private var connectingDelayMilliseconds: UInt64 {
            switch self {
            case .connectingVesc, .connectingEuc: 5_000
            case .eskate, .populatedEskate: 0
            default: 1_000
            }
        }

        private var telemetryUpdateDelayMilliseconds: UInt64 {
            guard dynamicTelemetryUpdate != nil || refreshesVescSafetyState else { return 0 }
            return self == .autoDynamicVescLiveActivity ? 8_000 : 1_500
        }

        private var telemetry: TelemetrySnapshot {
            if isEuc {
                #if os(iOS) && targetEnvironment(simulator)
                    if CutoutWebsiteScreenshotFixture.screen == .tune {
                        return TelemetrySnapshot(
                            speed: Speed(value: 0),
                            speedSource: .reported,
                            speedQuality: .known,
                            operatingState: .parked,
                            voltage: Voltage(value: 120_000),
                            batteryCurrent: BatteryCurrent.currentOut(milliamps: 0),
                            power: Power(value: 0),
                            controllerTemperature: Temperature(value: 36_000),
                            pwm: DutyCycle(permille: 0),
                            batteryLevelReported: BatteryLevel(value: 78)
                        )
                    }
                    if let telemetry = CutoutWebsiteScreenshotFixture.eucRideTelemetry() { return telemetry }
                #endif
                return TelemetrySnapshot(
                    speed: Speed(value: 12_000),
                    speedSource: .reported,
                    speedQuality: .known,
                    operatingState: .riding,
                    voltage: Voltage(value: 82_000),
                    batteryCurrent: BatteryCurrent.currentOut(milliamps: 8_000),
                    controllerTemperature: Temperature(value: 31_000),
                    batteryLevelReported: BatteryLevel(value: 64)
                )
            }
            return TelemetrySnapshot(
                speed: Speed(value: 8_000),
                speedSource: .reported,
                speedQuality: .known,
                operatingState: .riding,
                vescOperatingMode: testVescOperatingMode,
                vescWarning: testVescWarning,
                vescStopReason: testVescStopReason,
                voltage: Voltage(value: 50_400),
                batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_000),
                controllerTemperature: Temperature(value: 32_000),
                pwm: DutyCycle(permille: self == .autoCriticalVescLiveActivity ? 850 : 230),
                batteryLevelReported: BatteryLevel(value: 72)
            )
        }

        private var dynamicTelemetryUpdate: TelemetrySnapshot? {
            switch self {
            case .dynamicVesc, .autoDynamicVescLiveActivity:
                TelemetrySnapshot(
                    speed: Speed(value: 16_000),
                    speedSource: .reported,
                    speedQuality: .known,
                    operatingState: .riding,
                    voltage: Voltage(value: 62_000),
                    batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_000),
                    motorCurrent: PhaseCurrent(value: 20_000),
                    controllerTemperature: Temperature(value: 43_000),
                    motorTemperature: Temperature(value: 49_000),
                    pwm: DutyCycle(permille: 720),
                    batteryLevelReported: BatteryLevel(value: 71)
                )
            case .dynamicEuc:
                TelemetrySnapshot(
                    speed: Speed(value: 18_000),
                    speedSource: .reported,
                    speedQuality: .known,
                    operatingState: .riding,
                    voltage: Voltage(value: 80_000),
                    batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
                    controllerTemperature: Temperature(value: 35_000),
                    batteryLevelReported: BatteryLevel(value: 61)
                )
            default:
                nil
            }
        }

        private var eucBmsSnapshot: BmsSnapshot {
            if let flag = CommandLine.arguments.firstIndex(of: "-CUTOUT_UI_TEST_BMS_COUNT"),
                CommandLine.arguments.indices.contains(flag + 1),
                let count = Int(CommandLine.arguments[flag + 1]), count > 0
            {
                return BmsSnapshot(
                    topology: BmsTopology(
                        layoutLabel: "15 observed BMS groups", seriesGroupCount: nil, parallelCount: nil, packCount: 1,
                        bmsCount: 1, confidence: .unverified),
                    pageSelector: 6,
                    cellDelta: VoltageDelta(value: 16),
                    lowestGroupIndex: 1,
                    observedGroupCount: count,
                    highestGroupIndex: count,
                    highestTemperature: Temperature(value: 21_800),
                    temperatureReadings: [21_800, 21_600, 21_500, 21_700, 21_600, 21_800].map {
                        Temperature(value: $0)
                    },
                    groups: (1...count).map { index in
                        BmsGroupSnapshot(
                            index: index,
                            label: "page \((index - 1) / 15 + 1) · group \((index - 1) % 15 + 1)",
                            voltage: Voltage(
                                value: index == 1
                                    ? 4_177
                                    : (index == count
                                        ? 4_193 : (index <= 15 || (31...45).contains(index) ? 4_181 : 4_192)))
                        )
                    }
                )
            }
            return makeEucBmsSnapshot(groups: [
                BmsGroupSnapshot(
                    index: 7,
                    label: "right pack group 7",
                    voltage: Voltage(value: 4_036),
                    temperature: Temperature(value: 38_000),
                    isBalancing: true,
                    alertLevel: .warning,
                    detail: "lowest group"
                ),
                BmsGroupSnapshot(
                    index: 12,
                    label: "right pack group 12",
                    voltage: Voltage(value: 4_060),
                    temperature: Temperature(value: 34_000),
                    isBalancing: true,
                    alertLevel: .nominal
                ),
            ])
        }

        private var eucBmsOverviewSnapshot: BmsSnapshot {
            makeEucBmsSnapshot(groups: [])
        }

        private func makeEucBmsSnapshot(groups: [BmsGroupSnapshot]) -> BmsSnapshot {
            BmsSnapshot(
                topology: BmsTopology(
                    layoutLabel: "20S4P test pack",
                    seriesGroupCount: 20,
                    parallelCount: 4,
                    packCount: 1,
                    bmsCount: 1,
                    confidence: .verified
                ),
                pageKind: "overview",
                pageVerification: .hardwareVerified,
                energyPercent: BatteryLevel(value: 64),
                voltage: Voltage(value: 82_000),
                current: BatteryCurrent.currentOut(milliamps: 8_000),
                cellDelta: VoltageDelta(value: 24),
                lowestGroupIndex: 7,
                observedGroupCount: 2,
                highestGroupIndex: 12,
                highestTemperature: Temperature(value: 38_000),
                temperatureReadings: [Temperature(value: 38_000), Temperature(value: 34_000)],
                highestTemperatureLabel: "right pack",
                balancingSummary: "balancing 2 groups",
                balancingDetail: "groups 7 and 12",
                faultSummary: "no active faults",
                faultDetail: "last fault unavailable",
                groups: groups
            )
        }

        private var eucUnknownTopologyBmsSnapshot: BmsSnapshot {
            BmsSnapshot(
                topology: BmsTopology(
                    layoutLabel: "topology unverified",
                    seriesGroupCount: nil,
                    parallelCount: nil,
                    packCount: 1,
                    bmsCount: 1,
                    confidence: .unverified
                ),
                voltage: Voltage(value: 82_000),
                faultSummary: "BMS found, map unknown",
                faultDetail: "Awaiting a verified topology.",
                faults: [BmsFault(code: "0x0040", label: "needs decoder", alertLevel: .warning)],
                captureActionTitle: "Record unsupported pack",
                captureActionState: "disabled for launch"
            )
        }
    }

    /// Drives the real app-owned music monitor and command path without an installed music app.
    @MainActor
    final class CutoutUITestMusicMonitor: AppleMusicMonitorDriving {
        private var state: MobileMusicPlaybackStateDto
        private var trackNumber = 1
        private let emitsObservations: Bool
        private let previousOnly: Bool
        private var onObservation: (@MainActor (MusicProviderObservation) -> Void)?

        private init(
            state: MobileMusicPlaybackStateDto, emitsObservations: Bool = true, previousOnly: Bool = false
        ) {
            self.state = state
            self.emitsObservations = emitsObservations
            self.previousOnly = previousOnly
        }

        static func resolve() -> CutoutUITestMusicMonitor? {
            #if os(iOS) && targetEnvironment(simulator)
                if let screen = CutoutWebsiteScreenshotFixture.screen {
                    guard screen == .eucMain else { return nil }
                    return CutoutUITestMusicMonitor(state: .playing)
                }
            #endif
            let value = UserDefaults.standard.string(forKey: "CUTOUT_UI_TEST_MUSIC")
            return switch value {
            case "playing": CutoutUITestMusicMonitor(state: .playing)
            case "paused": CutoutUITestMusicMonitor(state: .paused)
            case "recovery": CutoutUITestMusicMonitor(state: .stale)
            case "silent": CutoutUITestMusicMonitor(state: .stopped, emitsObservations: false)
            case "previous-only": CutoutUITestMusicMonitor(state: .playing, previousOnly: true)
            default: nil
            }
        }

        func requestAuthorization(allowPrompt: Bool) async -> Bool { true }

        func unauthorizedSnapshot(observedAtMs: UInt64) -> MobileMusicSnapshotDto {
            snapshot(observedAtMs: observedAtMs)
        }

        func startMonitoring(
            observedAtMs: @escaping @MainActor () -> UInt64,
            onObservation: @escaping @MainActor (MusicProviderObservation) -> Void
        ) async {
            self.onObservation = onObservation
            refreshObservation(observedAtMs: observedAtMs())
        }

        func stopMonitoring() { onObservation = nil }
        func applySuspension(_ suspension: MobileMusicProviderSuspension) {}

        func refreshObservation(observedAtMs: UInt64) {
            guard emitsObservations else { return }
            onObservation?(MusicProviderObservation(snapshot: snapshot(observedAtMs: observedAtMs)))
        }

        func perform(_ command: MobileMusicCommandDto) -> MusicCommandOutcome {
            switch command {
            case .play: state = .playing
            case .pause: state = .paused
            case .next: trackNumber += 1
            case .previous: trackNumber = max(1, trackNumber - 1)
            case .openProvider: return .unavailable
            }
            return .accepted
        }

        private func snapshot(observedAtMs: UInt64) -> MobileMusicSnapshotDto {
            MobileMusicSnapshotDto(
                provider: .appleMusic,
                sessionId: "ui-test-music",
                state: state,
                item: .init(
                    identifier: "ui-test-track-\(trackNumber)",
                    title: screenshotTrack ? "Dusk on Colfax" : "Everything In Its Right Place \(trackNumber)",
                    artist: screenshotTrack ? "Mira Sol" : "Radiohead"
                ),
                positionMilliseconds: 45_000,
                durationMilliseconds: 240_000,
                observedAtMs: observedAtMs,
                capabilities: state == .stale || previousOnly
                    ? .init(previous: previousOnly, play: false, pause: false, next: false, openProvider: true)
                    : .init(previous: true, play: true, pause: true, next: true, openProvider: false)
            )
        }

        private var screenshotTrack: Bool {
            #if os(iOS) && targetEnvironment(simulator)
                return CutoutWebsiteScreenshotFixture.screen == .eucMain
            #else
                return false
            #endif
        }
    }
    /// One real Rust-backed route in an isolated Simulator database.
    enum CutoutUITestLiveRouteFixture {
        static func runIfRequested(database: RideDatabaseHandle) async throws {
            #if os(iOS) && targetEnvironment(simulator)
                guard CommandLine.arguments.contains("--seed-ui-test-live-route") else { return }
                guard CutoutUITestSessionFixture(arguments: CommandLine.arguments) != nil,
                    let rawID = ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_RIDE_DATABASE_ID"],
                    UUID(uuidString: rawID) != nil
                else { throw CocoaError(.coderInvalidValue) }
                try await Task.detached(priority: .utility) {
                    let wall = UInt64(Date().timeIntervalSince1970 * 1_000)
                    let monotonic = UInt64(ProcessInfo.processInfo.systemUptime * 1_000)
                    let id = try database.createRideWithMonotonicStart(
                        source: .live,
                        createdAtMilliseconds: wall,
                        monotonicCreatedAtMilliseconds: monotonic
                    )
                    _ = try database.transition(id: id, event: .start, monotonicAtMilliseconds: monotonic)
                    let admitted = try database.appendLocation(
                        id: id,
                        location: MobileRideLocationDto(
                            latitudeDegrees: 39.7392,
                            longitudeDegrees: -104.9903,
                            monotonicMilliseconds: monotonic,
                            wallClockUnixMilliseconds: wall,
                            horizontalAccuracyMillimetres: 3_000,
                            source: .live
                        )
                    )
                    guard admitted == .accepted,
                        let record = try database.findRide(rideId: id),
                        record.state == .active, record.summary.pointCount == 1
                    else { throw CocoaError(.coderInvalidValue) }
                }.value
            #endif
        }
    }

    /// Opt-in Simulator data for exercising the real saved-history queries and navigation.
    /// Rust creates IDs, admits samples, computes summaries, and applies lifecycle transitions.
    enum CutoutUITestSavedRideFixture {
        private static let receiptKey = "io.cutout.ui-test.saved-ride-receipts.v2"

        private static var isEnabled: Bool {
            #if os(iOS) && targetEnvironment(simulator)
                CommandLine.arguments.contains("--seed-ui-test-ride-history")
                    && CutoutUITestSessionFixture(arguments: CommandLine.arguments) != nil
            #else
                false
            #endif
        }

        static var accessibilityValue: String? {
            guard isEnabled, let ids = UserDefaults.standard.stringArray(forKey: receiptKey) else { return nil }
            return "saved-rides:\(ids.joined(separator: ","))"
        }

        static var hasValidatedReceipts: Bool {
            guard let accessibilityValue,
                accessibilityValue.hasPrefix("saved-rides:")
            else { return false }
            let ids = accessibilityValue.dropFirst("saved-rides:".count).split(separator: ",")
            return ids.count == 2 && ids.allSatisfy { UUID(uuidString: String($0)) != nil }
        }

        static func runIfRequested(database: RideDatabaseHandle) async throws {
            guard isEnabled else { return }
            try await Task.detached(priority: .utility) {
                let nowWall = UInt64(Date().timeIntervalSince1970 * 1_000)
                let nowMonotonic = UInt64(ProcessInfo.processInfo.systemUptime * 1_000)
                let recentWindow = MobileRideMapLimits.rustOwned.historyRecentWindowMilliseconds
                let cutoff = nowWall > recentWindow ? nowWall - recentWindow : 0
                let defaults = UserDefaults.standard
                if let existing = defaults.stringArray(forKey: receiptKey), existing.count == 2,
                    Set(existing).count == 2
                {
                    let records = try existing.compactMap { value -> MobileRideRecordDto? in
                        guard let uuid = UUID(uuidString: value)?.uuid else { return nil }
                        let id = MobileRideIdDto(bytes: withUnsafeBytes(of: uuid) { Data($0) })
                        return try database.findRide(rideId: id)
                    }
                    if records.count == 2,
                        records.allSatisfy({
                            $0.state == .saved && $0.summary.pointCount == 3
                                && $0.createdAtMilliseconds >= cutoff && $0.createdAtMilliseconds <= nowWall
                        })
                    {
                        return
                    }
                }
                let routeCount = Int(MobileRideMapLimits.rustOwned.historyPageLimit) + 1
                let totalOffset = UInt64(routeCount + 1) * 3_000
                guard nowWall > totalOffset, nowMonotonic > totalOffset else {
                    throw CocoaError(.coderInvalidValue)
                }
                var receipts: [String] = []
                for index in 0..<routeCount {
                    try Task.checkCancellation()
                    let offset = UInt64(index) * 3_000
                    let startedMonotonic = nowMonotonic - totalOffset + offset
                    let startedWall = nowWall - totalOffset + offset
                    let id = try database.createRideWithMonotonicStart(
                        source: .live,
                        createdAtMilliseconds: startedWall,
                        monotonicCreatedAtMilliseconds: startedMonotonic
                    )
                    _ = try database.transition(id: id, event: .start, monotonicAtMilliseconds: startedMonotonic)
                    for point in 0..<3 {
                        let elapsed = UInt64(point) * 1_000
                        let admitted = try database.appendLocation(
                            id: id,
                            location: MobileRideLocationDto(
                                latitudeDegrees: 39.7 + Double(index) * 0.01 + Double(point) * 0.0001,
                                longitudeDegrees: -104.9,
                                monotonicMilliseconds: startedMonotonic + elapsed,
                                wallClockUnixMilliseconds: startedWall + elapsed,
                                horizontalAccuracyMillimetres: 3_000,
                                source: .live
                            )
                        )
                        guard admitted == .accepted else { throw CocoaError(.coderInvalidValue) }
                    }
                    _ = try database.transition(id: id, event: .stop, monotonicAtMilliseconds: startedMonotonic + 2_000)
                    _ = try database.transition(id: id, event: .save, monotonicAtMilliseconds: startedMonotonic + 2_000)
                    guard id.bytes.count == 16,
                        let record = try database.findRide(rideId: id), record.state == .saved,
                        record.summary.pointCount == 3
                    else { throw CocoaError(.coderInvalidValue) }
                    if index == 0 || index == routeCount - 1 {
                        receipts.append(NSUUID(uuidBytes: [UInt8](id.bytes)).uuidString.lowercased())
                    }
                }
                // Reuse the same validated Rust receipts when this explicit fixture relaunches.
                defaults.set(receipts, forKey: receiptKey)
            }.value
        }
    }
    actor CutoutUITestLiveActivityManager: LiveActivityRideLifecycleManaging {
        private var activityID: String?

        func start(
            snapshot _: LiveActivityRideSnapshot,
            rideSessionIdentity: LiveActivityRideSessionIdentity,
            staleAfterMilliseconds _: UInt64,
            freshnessExpiresAt _: Date
        ) async throws -> LiveActivityRideStartOutcome {
            let id = "ui-test-\(rideSessionIdentity.sessionID)"
            if activityID == id { return .adopted(activityID: id) }
            activityID = id
            return .started(activityID: id)
        }

        func update(
            snapshot _: LiveActivityRideSnapshot,
            staleAfterMilliseconds _: UInt64,
            freshnessExpiresAt _: Date
        ) async throws -> LiveActivityRideUpdateOutcome {
            guard let activityID else { throw LiveActivityRideLifecycleError.activityUnavailable }
            return LiveActivityRideUpdateOutcome(activityID: activityID)
        }

        func end(reason _: LiveActivityRideLifecycleEndReason) async throws -> LiveActivityRideEndOutcome {
            let ids = activityID.map { [$0] } ?? []
            activityID = nil
            return LiveActivityRideEndOutcome(activityIDs: ids)
        }
    }
#endif

#if DEBUG && os(iOS) && targetEnvironment(simulator)
    /// Fails one real History refresh only for the explicitly seeded UI test session.
    /// All other operations continue through the same Rust-backed state instance.
    final class CutoutUITestHistoryQuery: FixtureRideHistoryQuerying, @unchecked Sendable {
        private let base: MobileRideMapState
        private let lock = NSLock()
        private var shouldFailMatchingRefresh = true

        init(base: MobileRideMapState) {
            self.base = base
        }

        func projectStoredPoints(
            rideID: String,
            budget: UInt32,
            viewport: MobileGeoBoundsDto?,
            privacy: MobileRideMapRoutePrivacyPolicy,
            cancellation: MobileRideMapProjectionCancellation?
        ) throws -> MobileRideMapRouteProjection {
            try base.projectStoredPoints(
                rideID: rideID,
                budget: budget,
                viewport: viewport,
                privacy: privacy,
                cancellation: cancellation
            )
        }

        func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto {
            try await base.storedMusicHistoryAsync(rideID: rideID)
        }

        func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto] {
            try base.storedHistoryVehicleOptions()
        }

        func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto? {
            try base.storedHistoryRide(rideID: rideID)
        }

        func storedHistoryRide(
            rideID: String,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideMapHistorySummaryDto? {
            try base.storedHistoryRide(rideID: rideID, filter: filter)
        }

        func storedHistoryPage(
            cursor: MobileRideCursorDto?,
            limit: UInt32,
            filter: MobileRideHistoryFilterDto?
        ) throws -> MobileRideMapHistoryPageDto {
            if shouldFailRefresh(cursor: cursor, filter: filter) {
                throw MobileRideMapError.storageError("UI test failed one All time history refresh")
            }
            // Keep the UI fixture scrollable in a few gestures while Rust still owns real cursors.
            return try base.storedHistoryPage(cursor: cursor, limit: min(limit, 2), filter: filter)
        }

        func storedPointsAfter(
            rideId: String,
            afterCursor: UInt64?,
            limit: UInt32
        ) throws -> MobileRideMapPointBatchDto {
            try base.storedPointsAfter(rideId: rideId, afterCursor: afterCursor, limit: limit)
        }

        func projectRideDetailTimeline(
            rideID: String,
            maxPoints: UInt32
        ) throws -> MobileProjectedRideDetailTimelineDto {
            try base.projectRideDetailTimeline(rideID: rideID, maxPoints: maxPoints)
        }

        func rideHistoryRollup(
            period: MobileRideHistoryPeriodDto,
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryRollupDto {
            try base.rideHistoryRollup(period: period, nowWallClockMs: nowWallClockMs, filter: filter)
        }

        func rideHistoryAnalytics(
            nowWallClockMs: UInt64,
            filter: MobileRideHistoryFilterDto
        ) throws -> MobileRideHistoryAnalyticsDto {
            try base.rideHistoryAnalytics(nowWallClockMs: nowWallClockMs, filter: filter)
        }

        func projectRouteThumbnails(
            rideIDs: [String],
            maxPointsPerRide: UInt32
        ) throws -> [String: [MobileRouteThumbnailPointDto]] {
            try base.projectRouteThumbnails(rideIDs: rideIDs, maxPointsPerRide: maxPointsPerRide)
        }

        private func shouldFailRefresh(
            cursor: MobileRideCursorDto?,
            filter: MobileRideHistoryFilterDto?
        ) -> Bool {
            guard cursor == nil, let filter,
                filter.createdAfterMilliseconds == nil,
                filter.vehicleIdentity == nil,
                filter.searchText == nil,
                filter.includeShortRides
            else { return false }

            lock.lock()
            defer { lock.unlock() }
            guard shouldFailMatchingRefresh else { return false }
            shouldFailMatchingRefresh = false
            return true
        }
    }

    enum CutoutUITestHistoryQueryFixture {
        static func provider(base: MobileRideMapState) -> RideHistoryQueryProvider? {
            guard CommandLine.arguments.contains("--fail-ui-test-history-refresh-once"),
                CutoutUITestSavedRideFixture.hasValidatedReceipts
            else { return nil }
            let query = CutoutUITestHistoryQuery(base: base)
            return { query }
        }
    }
#endif

#if DEBUG && targetEnvironment(simulator)
    /// Representative typed view input, enabled only by the explicit secondary-readings UI test flag.
    /// It exercises rendering and accessibility; it does not simulate physical telemetry or GPS acquisition.
    enum CutoutUITestSecondaryRideFixture {
        private static var fixture: CutoutUITestSessionFixture? {
            guard CommandLine.arguments.contains("--ui-test-ride-secondary-readings") else { return nil }
            return CutoutUITestSessionFixture.resolve(
                environmentValue: ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_FIXTURE"],
                persistedValue: UserDefaults.standard.string(forKey: "CUTOUT_UI_TEST_FIXTURE"),
                arguments: CommandLine.arguments
            )
        }

        static func eucRideState(at now: MonotonicMilliseconds) -> EucRideScreenState? {
            guard fixture?.isEuc == true else { return nil }
            let estimate = MobileChargeTimeEstimateDto(
                lower: MobileDurationDto(milliseconds: 90_000),
                expected: MobileDurationDto(milliseconds: 120_000),
                upper: MobileDurationDto(milliseconds: 180_000),
                kind: .atPresentCurrent,
                confidence: .medium,
                currentRate: MobileCurrentRateSummaryDto(
                    meanMilliamps: 2_000, minimumMilliamps: 1_900,
                    maximumMilliamps: 2_100, variabilityPermille: 100
                ),
                batteryLevel: BatteryLevelReading(
                    value: BatteryLevel(value: 64), source: .reported,
                    quality: .known, verification: .unverified
                ),
                batteryLevelBasis: .reported,
                batteryProfileId: nil,
                capacitySource: .estimated,
                voltageSag: nil,
                calculatedAt: MobileMonotonicMillisDto(milliseconds: now.rawValue),
                validUntil: MobileMonotonicMillisDto(milliseconds: now.rawValue + 60_000)
            )
            let telemetry = TelemetrySnapshot(
                at: now,
                speed: Speed(value: 0),
                operatingState: .charging,
                voltage: Voltage(value: 82_000),
                batteryCurrent: BatteryCurrent.currentOut(milliamps: 2_000),
                power: Power(value: 164_000),
                powerFlow: .charging,
                controllerTemperature: Temperature(value: 31_000),
                pwm: DutyCycle(permille: 0),
                limpHomeRange: Distance(value: 22_852_500),
                batteryLevelReported: BatteryLevel(value: 64),
                chargeEstimate: .withPresentationFixture(
                    MobileChargeEstimateStateDto(
                        phase: .available(estimate: estimate),
                        voltageSag: nil,
                        resetReason: nil
                    ))
            )
            return EucRideScreenState(
                phase: .live,
                displayState: RideDisplayState(
                    speed: SpeedReadout(snapshot: telemetry), telemetry: telemetry, lastUpdate: now
                )
            )
        }

        static func phoneLocationReadback(at now: MonotonicMilliseconds) -> PhoneLocationReadback? {
            guard fixture?.isEuc == true else { return nil }
            let sourceTime = Date().timeIntervalSince1970
            let state = MobilePhoneLocationState()
            _ = state.ingest(
                sample: MobilePhoneLocationSampleDto(
                    wallClockUnixMs: UInt64(sourceTime * 1_000),
                    sourceTimestampUnixSeconds: sourceTime,
                    latitudeDegrees: 39.7, longitudeDegrees: -104.9,
                    altitudeMeters: 1_600, horizontalAccuracyMeters: 4,
                    verticalAccuracyMeters: 6, speedMetersPerSecond: 3,
                    speedAccuracyMetersPerSecond: 0.2, courseDegrees: 90,
                    courseAccuracyDegrees: 3
                ))
            return PhoneLocationReadback(snapshot: state.currentSnapshot(), receivedAt: now)
        }

        static func vescRideSnapshot(at now: MonotonicMilliseconds) -> VescRideSnapshot? {
            guard fixture?.isRefloatVesc == true else { return nil }
            return VescRideSnapshot(
                title: "VESC", vehicleKind: .onewheel, application: .refloat,
                controllerState: .unknown, operatingState: .riding, warning: .none,
                boardSpeed: Speed(value: 8_000), dutyCycle: DutyCycle(permille: 230),
                dutyHeadroom: BatteryLevel(value: 77),
                batteryVoltage: Voltage(value: 50_400),
                batteryLevelReported: BatteryLevel(value: 72),
                batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_000),
                motorCurrent: PhaseCurrent(value: 5_000),
                boardAngle: Angle(value: 1_500),
                controllerTemperature: Temperature(value: 32_000),
                motorTemperature: Temperature(value: 28_000),
                footpad: FootpadTelemetry(
                    state: 3, contactState: .both,
                    adc1Milliunits: 1_250, adc2Milliunits: 875
                ),
                lastUpdate: now
            )
        }
    }
#endif
