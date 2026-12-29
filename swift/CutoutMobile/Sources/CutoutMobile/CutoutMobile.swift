import CutoutMobileFFI
import Foundation
import OSLog

public typealias Angle = CutoutMobileFFI.Angle
public typealias BatteryCurrent = CutoutMobileFFI.BatteryCurrent

extension BatteryCurrent {
    public var magnitudeMilliamps: UInt32 {
        switch self {
        case .zero: 0
        case .currentIn(let milliamps), .currentOut(let milliamps), .unknown(let milliamps): milliamps
        }
    }

    public var displayText: String {
        let magnitude = RideUnits.currentText(milliamps: magnitudeMilliamps)
        if magnitude == RideUnits.currentText(milliamps: 0) {
            return pevLocalizedText("battery.current.zero", magnitude)
        }
        return switch self {
        case .zero: pevLocalizedText("battery.current.zero", magnitude)
        case .currentIn: pevLocalizedText("battery.current.in", magnitude)
        case .currentOut: pevLocalizedText("battery.current.out", magnitude)
        case .unknown: pevLocalizedText("battery.current.unknown", magnitude)
        }
    }
}

public typealias BatteryLevel = CutoutMobileFFI.BatteryLevel
public typealias Distance = CutoutMobileFFI.Distance
public typealias MobileRideMapLiveActivityStatisticsDto = CutoutMobileFFI.MobileRideMapLiveActivityStatisticsDto
public typealias DutyCycle = CutoutMobileFFI.DutyCycle
public typealias MobilePhoneLocationSnapshotDto = CutoutMobileFFI.MobilePhoneLocationSnapshotDto
public typealias PhaseCurrent = CutoutMobileFFI.PhaseCurrent
public typealias Power = CutoutMobileFFI.Power
public typealias PowerFlowDirection = CutoutMobileFFI.PowerFlowDirection
public typealias RiderDashboardMetricDescriptor = CutoutMobileFFI.MobileRiderDashboardMetricDescriptorDto
public typealias RiderDashboardProjection = CutoutMobileFFI.MobileRiderDashboardProjectionDto
public typealias RiderHeadroomValue = CutoutMobileFFI.MobileRiderHeadroomValueDto
public typealias RiderPowerSource = CutoutMobileFFI.MobileRiderPowerSourceDto
public typealias RiderSafetyMetricDescriptor = CutoutMobileFFI.MobileRiderSafetyMetricDescriptorDto
public typealias RiderThermalReadback = CutoutMobileFFI.MobileRiderThermalReadbackDto
public typealias Speed = CutoutMobileFFI.Speed
public typealias Temperature = CutoutMobileFFI.Temperature
public typealias Voltage = CutoutMobileFFI.Voltage
public typealias VoltageDelta = CutoutMobileFFI.VoltageDelta

public struct MonotonicMilliseconds: Equatable, Hashable, Sendable {
    public let rawValue: UInt64

    public init(_ rawValue: UInt64) {
        self.rawValue = rawValue
    }

    public func elapsed(since start: Self) -> Self {
        Self(rawValue >= start.rawValue ? rawValue - start.rawValue : 0)
    }

    var dto: MobileMonotonicMillisDto {
        MobileMonotonicMillisDto(milliseconds: rawValue)
    }
}

public struct TransportWriteLimitBytes: Equatable, Hashable, Sendable {
    public let rawValue: UInt16

    public init(_ rawValue: UInt16) {
        self.rawValue = rawValue
    }

    var dto: MobileTransportWriteLimitDto {
        MobileTransportWriteLimitDto(bytes: rawValue)
    }
}

public enum DeviceDetectionProtocolFamily: Equatable, Hashable, Sendable {
    case veteranLeaperkimNosfet
    case begodeGotway
    case vesc
    case backfire
    case catalog

    public init(_ dto: MobileProtocolFamilyDto) {
        switch dto {
        case .veteranLeaperkimNosfet:
            self = .veteranLeaperkimNosfet
        case .begodeGotway:
            self = .begodeGotway
        case .vesc:
            self = .vesc
        case .backfire:
            self = .backfire
        case .catalog:
            self = .catalog
        }
    }

    public var dto: MobileProtocolFamilyDto {
        switch self {
        case .veteranLeaperkimNosfet:
            .veteranLeaperkimNosfet
        case .begodeGotway:
            .begodeGotway
        case .vesc:
            .vesc
        case .backfire:
            .backfire
        case .catalog:
            .catalog
        }
    }

    var electricUnicycleModel: ElectricUnicycleModel? {
        switch self {
        case .veteranLeaperkimNosfet: .aero
        case .begodeGotway: .falcon
        case .vesc, .backfire, .catalog: nil
        }
    }

    public var allowsRoutelessAdmission: Bool {
        self == .vesc || self == .backfire || self == .catalog
    }

    var detectionAnnotation: String {
        switch self {
        case .veteranLeaperkimNosfet: "veteran_leaperkim_nosfet"
        case .begodeGotway: "begode_gotway"
        case .vesc: "vesc"
        case .backfire: "backfire"
        case .catalog: "catalog"
        }
    }
}

public enum DeviceDetectionPendingProbe: Equatable, Hashable, Sendable {
    case begodeName
    case begodeFirmware
    case begodeImu

    fileprivate init(_ dto: MobilePendingProbeDto) {
        switch dto {
        case .begodeName:
            self = .begodeName
        case .begodeFirmware:
            self = .begodeFirmware
        case .begodeImu:
            self = .begodeImu
        }
    }

    fileprivate var dto: MobilePendingProbeDto {
        switch self {
        case .begodeName:
            .begodeName
        case .begodeFirmware:
            .begodeFirmware
        case .begodeImu:
            .begodeImu
        }
    }
}

public struct DeviceDetectionResolution: Equatable, Hashable, Sendable {
    public let protocolFamily: DeviceDetectionProtocolFamily?
    public let catalogProtocolID: String?
    public let awaitsPassiveEvidence: Bool
    public let protocolConflict: Bool
    public let veteranProtocolModelID: UInt16?
    public let advertisedName: Data?
    public let modelBanner: Data?
    public let firmwareBanner: Data?
    public let imuBanner: Data?
    public let missingProbeResponse: DeviceDetectionPendingProbe?
    public let malformedProbeResponse: DeviceDetectionPendingProbe?

    init(_ record: DeviceDetectionResolutionRecord) {
        self.protocolFamily = record.protocolFamily.map(DeviceDetectionProtocolFamily.init)
        self.catalogProtocolID = record.catalogProtocolId
        self.awaitsPassiveEvidence = record.awaitsPassiveEvidence
        self.protocolConflict = record.protocolConflict
        self.veteranProtocolModelID = record.veteranProtocolModelId
        self.advertisedName = record.advertisedName
        self.modelBanner = record.modelBanner
        self.firmwareBanner = record.firmwareBanner
        self.imuBanner = record.imuBanner
        self.missingProbeResponse = record.missingProbeResponse.map(DeviceDetectionPendingProbe.init)
        self.malformedProbeResponse = record.malformedProbeResponse.map(DeviceDetectionPendingProbe.init)
    }
}

public enum IdentificationProbeFailure: Equatable, Hashable, Sendable {
    case timedOut
    case malformedResponse
    case conflictingEvidence
    case unsupported
}

extension DeviceDetectionResolution {
    public func discoveryCandidate(
        platformIdentifier: String,
        displayName: String,
        allowClosestMatch: Bool = false
    ) -> DiscoveryCandidate {
        let resolution = DeviceDetectionResolutionRecord(
            protocolFamily: protocolFamily.map(\.dto),
            catalogProtocolId: catalogProtocolID,
            awaitsPassiveEvidence: awaitsPassiveEvidence,
            protocolConflict: protocolConflict,
            veteranProtocolModelId: veteranProtocolModelID,
            advertisedName: advertisedName,
            modelBanner: modelBanner,
            firmwareBanner: firmwareBanner,
            imuBanner: imuBanner,
            missingProbeResponse: missingProbeResponse.map(\.dto),
            malformedProbeResponse: malformedProbeResponse.map(\.dto)
        )
        if allowClosestMatch {
            return mobileDiscoveryCandidateFromClosestDetectionResolution(
                platformIdentifier: platformIdentifier,
                displayName: displayName,
                resolution: resolution
            )
        }
        return mobileDiscoveryCandidateFromDetectionResolution(
            platformIdentifier: platformIdentifier,
            displayName: displayName,
            resolution: resolution
        )
    }

}

public enum DeviceDetectionGattRole: Equatable, Hashable, Sendable {
    case read
    case write
    case writeWithoutResponse
    case notify
    case indicate

    fileprivate var dto: MobileGattRoleDto {
        switch self {
        case .read:
            .read
        case .write:
            .write
        case .writeWithoutResponse:
            .writeWithoutResponse
        case .notify:
            .notify
        case .indicate:
            .indicate
        }
    }
}

public struct DeviceDetectionGattFingerprint: Equatable, Hashable, Sendable {
    public let service: Data
    public let characteristic: Data
    public let roles: [DeviceDetectionGattRole]
    public let verification: VerificationState

    public init(
        service: Data,
        characteristic: Data,
        roles: [DeviceDetectionGattRole],
        verification: VerificationState
    ) {
        self.service = service
        self.characteristic = characteristic
        self.roles = roles
        self.verification = verification
    }

    fileprivate var dto: MobileGattFingerprintDto {
        MobileGattFingerprintDto(
            service: service,
            characteristic: characteristic,
            roles: roles.map(\.dto),
            verification: verification.dto
        )
    }
}

public final class DeviceDetectionSession {
    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "device-detection")
    private let inner: CutoutSessionStateHandle

    public convenience init() {
        self.init(sessionState: CutoutSessionStateHandle())
    }

    init(sessionState: CutoutSessionStateHandle) {
        self.inner = sessionState
    }

    private var currentToken: ConnectionAttemptToken? {
        inner.connectionAttemptSnapshot().token
    }

    private func currentResolution() -> DeviceDetectionResolution {
        DeviceDetectionResolution(inner.resolution())
    }

    public func observeAdvertisement(name: Data?) -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeAdvertisementUnscoped(name: name).map(DeviceDetectionResolution.init)
                ?? currentResolution()
        }
        guard let resolution = inner.observeAdvertisementForAttempt(token: token, name: name) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    public func observeGatt(fingerprints: [DeviceDetectionGattFingerprint]) -> DeviceDetectionResolution {
        let fingerprints = fingerprints.map(\.dto)
        guard let token = currentToken else {
            return DeviceDetectionResolution(inner.observeGatt(fingerprints: fingerprints))
        }
        guard let resolution = inner.observeGattForAttempt(token: token, fingerprints: fingerprints)
        else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    public func observeNotification(bytes: Data) -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeNotificationUnscoped(bytes: bytes).map(DeviceDetectionResolution.init)
                ?? currentResolution()
        }
        guard let resolution = inner.observeNotificationForAttempt(token: token, bytes: bytes) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    func observeBegodeProbeWrite(
        bytes: Data,
        at startedAt: MonotonicMilliseconds
    ) -> DeviceDetectionPendingProbe? {
        let probe: MobilePendingProbeDto?
        if let token = currentToken {
            probe = inner.observeBegodeProbeWriteForAttemptAt(
                token: token,
                bytes: bytes,
                startedAtMs: startedAt.rawValue
            )
        } else {
            probe = inner.observeBegodeProbeWriteAt(bytes: bytes, startedAtMs: startedAt.rawValue)
        }
        return probe.map(DeviceDetectionPendingProbe.init)
    }

    func beginIdentificationProbe(at startedAt: MonotonicMilliseconds) -> IdentificationProbeOutcome {
        let outcome: CutoutMobileFFI.MobileIdentificationProbeOutcomeDto
        if let token = currentToken {
            guard
                let scoped = inner.beginIdentificationProbeForAttemptAt(
                    token: token,
                    startedAtMs: startedAt.rawValue
                )
            else { return .unsupported }
            outcome = scoped
        } else {
            outcome = inner.beginIdentificationProbeAt(startedAtMs: startedAt.rawValue)
        }
        switch outcome {
        case .noProbeNeeded:
            return .noProbeNeeded
        case .unsupported:
            return .unsupported
        case .writes(let writes):
            let probeWrites = writes.compactMap { write -> IdentificationProbeWrite? in
                guard let channel = BluetoothUuid(write.characteristic) else {
                    Self.logger.error(
                        "Ignored identification probe write with invalid UUID byte length \(write.characteristic.count, privacy: .public)"
                    )
                    return nil
                }
                return IdentificationProbeWrite(channel: channel, bytes: write.payload)
            }
            if !writes.isEmpty && probeWrites.isEmpty {
                return .unsupported
            }
            return .writes(probeWrites)
        case .alreadyPending:
            return .alreadyPending
        }
    }

    public func observeBegodeNameProbe() -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeNameProbeUnscoped().map(DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard let resolution = inner.observeBegodeNameProbeForAttempt(token: token) else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    func observeBegodeNameProbe(at startedAt: MonotonicMilliseconds) -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeNameProbeUnscopedAt(startedAtMs: startedAt.rawValue).map(
                DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard let resolution = inner.observeBegodeNameProbeForAttemptAt(token: token, startedAtMs: startedAt.rawValue)
        else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    public func observeBegodeFirmwareProbe() -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeFirmwareProbeUnscoped().map(DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard let resolution = inner.observeBegodeFirmwareProbeForAttempt(token: token) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    func observeBegodeFirmwareProbe(at startedAt: MonotonicMilliseconds) -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeFirmwareProbeUnscopedAt(startedAtMs: startedAt.rawValue).map(
                DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard
            let resolution = inner.observeBegodeFirmwareProbeForAttemptAt(token: token, startedAtMs: startedAt.rawValue)
        else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    public func observeBegodeImuProbe() -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeImuProbeUnscoped().map(DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard let resolution = inner.observeBegodeImuProbeForAttempt(token: token) else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    func observeBegodeImuProbe(at startedAt: MonotonicMilliseconds) -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return inner.observeBegodeImuProbeUnscopedAt(startedAtMs: startedAt.rawValue).map(
                DeviceDetectionResolution.init) ?? currentResolution()
        }
        guard let resolution = inner.observeBegodeImuProbeForAttemptAt(token: token, startedAtMs: startedAt.rawValue)
        else { return currentResolution() }
        return DeviceDetectionResolution(resolution)
    }

    public func observeBegodeNameProbeTimeout() -> DeviceDetectionResolution {
        guard let token = currentToken else { return DeviceDetectionResolution(inner.observeBegodeNameProbeTimeout()) }
        guard let resolution = inner.observeBegodeNameProbeTimeoutForAttempt(token: token) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    public func observeBegodeFirmwareProbeTimeout() -> DeviceDetectionResolution {
        guard let token = currentToken else {
            return DeviceDetectionResolution(inner.observeBegodeFirmwareProbeTimeout())
        }
        guard let resolution = inner.observeBegodeFirmwareProbeTimeoutForAttempt(token: token) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    public func observeBegodeImuProbeTimeout() -> DeviceDetectionResolution {
        guard let token = currentToken else { return DeviceDetectionResolution(inner.observeBegodeImuProbeTimeout()) }
        guard let resolution = inner.observeBegodeImuProbeTimeoutForAttempt(token: token) else {
            return currentResolution()
        }
        return DeviceDetectionResolution(resolution)
    }

    public var resolution: DeviceDetectionResolution {
        DeviceDetectionResolution(inner.resolution())
    }

    func expireBegodeProbeResponses(
        at now: MonotonicMilliseconds
    ) -> [DeviceDetectionPendingProbe] {
        guard let token = currentToken else {
            return inner.expireBegodeProbeResponsesUnscoped(nowMs: now.rawValue)
                .map(DeviceDetectionPendingProbe.init)
        }
        return inner.expireBegodeProbeResponsesForAttempt(token: token, nowMs: now.rawValue)
            .map(DeviceDetectionPendingProbe.init)
    }

    func markBegodeProbeResponsesMissing() -> [DeviceDetectionPendingProbe] {
        guard let token = currentToken else {
            return inner.markBegodeProbeResponsesMissingUnscoped().map(DeviceDetectionPendingProbe.init)
        }
        return inner.markBegodeProbeResponsesMissingForAttempt(token: token).map(DeviceDetectionPendingProbe.init)
    }

    func nextBegodeProbeExpiry() -> MonotonicMilliseconds? {
        inner.nextBegodeProbeExpiry().map(MonotonicMilliseconds.init)
    }

    func reset() {
        guard let token = currentToken else {
            inner.resetDeviceDetection()
            return
        }
        _ = inner.resetDeviceDetectionForAttempt(token: token)
    }
}

enum IdentificationProbeOutcome: Equatable, Sendable {
    case noProbeNeeded
    case unsupported
    case writes([IdentificationProbeWrite])
    case alreadyPending
}

struct IdentificationProbeWrite: Equatable, Sendable {
    let channel: BluetoothUuid
    let bytes: Data
}

public enum SessionActionKind: Equatable, Hashable, Sendable {
    case subscribe
    case write
    case event
    case disconnect
    case notificationIngest
    case faultHistoryReadback
    case bmsSnapshot

    fileprivate init(_ dto: MobileSessionOutputKindDto) {
        switch dto {
        case .subscribe:
            self = .subscribe
        case .write:
            self = .write
        case .event:
            self = .event
        case .disconnect:
            self = .disconnect
        case .notificationIngest:
            self = .notificationIngest
        case .faultHistoryReadback:
            self = .faultHistoryReadback
        case .bmsSnapshot:
            self = .bmsSnapshot
        }
    }
}

public struct SessionAction: Equatable, Hashable, Sendable {
    public let kind: SessionActionKind
    public let channel: Data
    public let bytes: Data
    public let writeMode: MobileWriteModeDto?
    /// Rust-owned transport operation identity for native receipt correlation.
    public let operationID: UInt64?
    /// Typed admission for application discovery, independent from the settings lane.
    public let applicationQuery: MobileApplicationQueryWriteDto?
    public let phoneDrive: MobilePhoneDriveWriteDto?
    public let faultHistoryReadback: FaultHistoryReadback?
    public let bmsSnapshot: BmsSnapshot?
    public let rawTelemetry: RawTelemetryReadback?
    /// True when this action carries a fresh Refloat realtime telemetry event.
    public let vescRealtimeTelemetry: Bool
    public let veteranProtocolModelId: UInt16?

    fileprivate init(
        kind: SessionActionKind,
        channel: Data,
        bytes: Data,
        writeMode: MobileWriteModeDto? = nil,
        operationID: UInt64? = nil,
        applicationQuery: MobileApplicationQueryWriteDto? = nil,
        phoneDrive: MobilePhoneDriveWriteDto? = nil,
        faultHistoryReadback: FaultHistoryReadback? = nil,
        bmsSnapshot: BmsSnapshot? = nil,
        rawTelemetry: RawTelemetryReadback? = nil,
        vescRealtimeTelemetry: Bool = false,
        veteranProtocolModelId: UInt16? = nil
    ) {
        self.kind = kind
        self.channel = channel
        self.bytes = bytes
        self.writeMode = writeMode
        self.operationID = operationID
        self.applicationQuery = applicationQuery
        self.phoneDrive = phoneDrive
        self.faultHistoryReadback = faultHistoryReadback
        self.bmsSnapshot = bmsSnapshot
        self.rawTelemetry = rawTelemetry
        self.vescRealtimeTelemetry = vescRealtimeTelemetry
        self.veteranProtocolModelId = veteranProtocolModelId
    }

    public static func subscribe(channel: Data) -> Self {
        Self(kind: .subscribe, channel: channel, bytes: Data())
    }

    public static func write(channel: Data, bytes: Data) -> Self {
        Self(kind: .write, channel: channel, bytes: bytes)
    }

    public static func event(channel: Data = Data(), bytes: Data = Data()) -> Self {
        Self(kind: .event, channel: channel, bytes: bytes)
    }

    public static func protocolIdentity(veteranModelId: UInt16) -> Self {
        Self(
            kind: .event,
            channel: Data(),
            bytes: Data(),
            veteranProtocolModelId: veteranModelId
        )
    }

    public static func disconnect() -> Self {
        Self(kind: .disconnect, channel: Data(), bytes: Data())
    }

    public static func notificationIngest() -> Self {
        Self(kind: .notificationIngest, channel: Data(), bytes: Data())
    }

    public static func withFaultHistoryReadback(_ readback: FaultHistoryReadback) -> Self {
        Self(
            kind: .faultHistoryReadback,
            channel: Data(),
            bytes: Data(),
            faultHistoryReadback: readback
        )
    }

    public static func withBmsSnapshot(_ snapshot: BmsSnapshot) -> Self {
        Self(
            kind: .bmsSnapshot,
            channel: Data(),
            bytes: Data(),
            bmsSnapshot: snapshot
        )
    }

    init(_ dto: MobileSessionOutputDto) {
        self.kind = SessionActionKind(dto.kind)
        self.channel = dto.channel
        self.bytes = dto.bytes
        self.writeMode = dto.writeMode
        self.operationID = dto.operationId
        self.applicationQuery = dto.applicationQuery
        self.phoneDrive = dto.phoneDrive
        self.faultHistoryReadback = dto.faultHistoryReadback.map(FaultHistoryReadback.init)
        self.bmsSnapshot = dto.bmsSnapshot.map(BmsSnapshot.init)
        self.rawTelemetry = dto.rawTelemetry.map(RawTelemetryReadback.init)
        self.vescRealtimeTelemetry = dto.vescRealtimeTelemetry
        self.veteranProtocolModelId = dto.veteranProtocolModelId
    }
}

public struct RawSettingField: Equatable, Hashable, Sendable {
    public let id: UInt16
    public let value: Int64

    public init(id: UInt16, value: Int64) {
        self.id = id
        self.value = value
    }

    fileprivate init(_ dto: MobileRawFieldValueDto) {
        self.id = dto.id
        self.value = dto.value
    }
}

public struct RawFloatField: Equatable, Hashable, Sendable {
    public let id: UInt16
    public let valueBits: UInt32

    fileprivate init(_ dto: MobileRawFloatFieldValueDto) {
        id = dto.id
        valueBits = dto.valueBits
    }
}

public struct RawTelemetryReadback: Equatable, Hashable, Sendable {
    public let fields: [RawSettingField]
    public let floatFields: [RawFloatField]

    fileprivate init(_ dto: MobileRawTelemetryReadbackDto) {
        fields = dto.fields.map(RawSettingField.init)
        floatFields = dto.floatFields.map(RawFloatField.init)
    }

    var dto: MobileRawTelemetryReadbackDto {
        MobileRawTelemetryReadbackDto(
            fields: fields.map { MobileRawFieldValueDto(id: $0.id, value: $0.value) },
            floatFields: floatFields.map {
                MobileRawFloatFieldValueDto(id: $0.id, valueBits: $0.valueBits)
            }
        )
    }
}

public struct FaultCode: Equatable, Hashable, Sendable {
    public let raw: RawSettingField

    public static func unknown(id: UInt16, value: Int64) -> Self {
        Self(raw: RawSettingField(id: id, value: value))
    }

    public init(raw: RawSettingField) {
        self.raw = raw
    }

    fileprivate init(_ dto: MobileFaultCodeDto) {
        self.raw = RawSettingField(dto.raw)
    }
}

public enum ReadbackSource: Equatable, Hashable, Sendable {
    case reported
    case calculated
    case estimated

    fileprivate init(_ dto: MobileValueSourceDto) {
        switch dto {
        case .reported:
            self = .reported
        case .calculated:
            self = .calculated
        case .estimated:
            self = .estimated
        }
    }
}

public enum ReadbackQuality: Equatable, Hashable, Sendable {
    case known
    case inferred

    fileprivate init(_ dto: MobileValueQualityDto) {
        switch dto {
        case .known:
            self = .known
        case .inferred:
            self = .inferred
        }
    }
}

public enum VerificationState: Equatable, Hashable, Sendable {
    case unverified
    case inferred
    case sourceVerified
    case hardwareVerified
    case sourceAndHardwareVerified

    fileprivate init(_ dto: MobileVerificationStatusDto) {
        switch dto {
        case .unverified:
            self = .unverified
        case .inferred:
            self = .inferred
        case .sourceVerified:
            self = .sourceVerified
        case .hardwareVerified:
            self = .hardwareVerified
        case .sourceAndHardwareVerified:
            self = .sourceAndHardwareVerified
        }
    }

    fileprivate var dto: MobileVerificationStatusDto {
        switch self {
        case .unverified:
            .unverified
        case .inferred:
            .inferred
        case .sourceVerified:
            .sourceVerified
        case .hardwareVerified:
            .hardwareVerified
        case .sourceAndHardwareVerified:
            .sourceAndHardwareVerified
        }
    }
}

public enum ChargeMode: Equatable, Hashable, Sendable {
    case unknown
    case charging
    case notCharging

    public var mobileValue: MobileChargeModeDto {
        switch self {
        case .unknown: .unknown
        case .charging: .charging
        case .notCharging: .notCharging
        }
    }

    fileprivate init(_ dto: MobileChargeModeDto) {
        switch dto {
        case .unknown:
            self = .unknown
        case .charging:
            self = .charging
        case .notCharging:
            self = .notCharging
        }
    }
}

public enum ChargeEstimateConfidence: Equatable, Hashable, Sendable {
    case low
    case medium
    case high

    fileprivate init(_ dto: MobileEstimateConfidenceDto) {
        switch dto {
        case .low:
            self = .low
        case .medium:
            self = .medium
        case .high:
            self = .high
        }
    }
}

public enum ChargeEstimateKind: Equatable, Hashable, Sendable {
    case atPresentCurrent
    case profileBackedTimeToFull
    case observedTaperTimeToFull
    case observedProgressTimeToFull

    fileprivate init(_ dto: MobileEstimateKindDto) {
        switch dto {
        case .atPresentCurrent:
            self = .atPresentCurrent
        case .profileBackedTimeToFull:
            self = .profileBackedTimeToFull
        case .observedProgressTimeToFull:
            self = .observedProgressTimeToFull
        case .observedTaperTimeToFull:
            self = .observedTaperTimeToFull
        }
    }
}

public enum ChargeEstimateUnavailableReason: Equatable, Hashable, Sendable {
    case notCharging
    case currentMissing
    case currentDirectionUnverified
    case currentTooSmall
    case batteryLevelMissing
    case capacityMissing
    case unsupportedProfile
    case unstableCurrent
    case staleInput
    case temperatureOutOfModel
    case contradictoryInputs

    fileprivate init(_ dto: MobileChargeEstimateUnavailableReasonDto) {
        switch dto {
        case .notCharging: self = .notCharging
        case .currentMissing: self = .currentMissing
        case .currentDirectionUnverified: self = .currentDirectionUnverified
        case .currentTooSmall: self = .currentTooSmall
        case .batteryLevelMissing: self = .batteryLevelMissing
        case .capacityMissing: self = .capacityMissing
        case .unsupportedProfile: self = .unsupportedProfile
        case .unstableCurrent: self = .unstableCurrent
        case .staleInput: self = .staleInput
        case .temperatureOutOfModel: self = .temperatureOutOfModel
        case .contradictoryInputs: self = .contradictoryInputs
        }
    }

    fileprivate var displayText: String {
        switch self {
        case .notCharging: pevLocalizedText("charge.estimate.unavailable.not_charging")
        case .currentMissing: pevLocalizedText("charge.estimate.unavailable.current_missing")
        case .currentDirectionUnverified: pevLocalizedText("charge.estimate.unavailable.current_direction_unverified")
        case .currentTooSmall: pevLocalizedText("charge.estimate.unavailable.current_too_small")
        case .batteryLevelMissing: pevLocalizedText("charge.estimate.unavailable.battery_level_missing")
        case .capacityMissing: pevLocalizedText("charge.estimate.unavailable.capacity_missing")
        case .unsupportedProfile: pevLocalizedText("charge.estimate.unavailable.unsupported_profile")
        case .unstableCurrent: pevLocalizedText("charge.estimate.unavailable.unstable_current")
        case .staleInput: pevLocalizedText("charge.estimate.unavailable.stale_input")
        case .temperatureOutOfModel: pevLocalizedText("charge.estimate.unavailable.temperature_out_of_model")
        case .contradictoryInputs: pevLocalizedText("charge.estimate.unavailable.contradictory_inputs")
        }
    }
}

public enum ChargeEstimateStateKind: Equatable, Hashable, Sendable {
    case full
    case balancing
    case collectingSamples
    case available
    case unavailable
    case stale
    case failed

    public func dashboardMetricValue(display: String) -> PevDashboardMetricValue {
        switch self {
        case .available:
            .available(display: display, accessibility: display)
        case .full, .balancing, .collectingSamples, .stale, .unavailable, .failed:
            .status(display: display, accessibility: display)
        }
    }
}

public enum BatteryLevelBasis: Equatable, Hashable, Sendable {
    case reported
    case profileEstimated

    fileprivate init(_ dto: MobileBatteryLevelBasisDto) {
        switch dto {
        case .reported: self = .reported
        case .profileEstimated: self = .profileEstimated
        }
    }
}

public enum ChargeCapacitySource: Equatable, Hashable, Sendable {
    case protocolProfile
    case hardwareMeasured
    case estimated

    fileprivate init(_ dto: MobileChargeCapacitySourceDto) {
        switch dto {
        case .protocolProfile: self = .protocolProfile
        case .hardwareMeasured: self = .hardwareMeasured
        case .estimated: self = .estimated
        }
    }

    fileprivate var dto: MobileChargeCapacitySourceDto {
        switch self {
        case .protocolProfile: .protocolProfile
        case .hardwareMeasured: .hardwareMeasured
        case .estimated: .estimated
        }
    }
}

public enum ChargeEstimateError: Equatable, Hashable, Sendable {
    case timestampOrder
    case arithmeticOverflow

    fileprivate init(_ dto: MobileChargeEstimateErrorDto) {
        switch dto {
        case .timestampOrder: self = .timestampOrder
        case .arithmeticOverflow: self = .arithmeticOverflow
        }
    }
}

public enum ChargeEstimateResetReason: Equatable, Hashable, Sendable {
    case sessionChanged
    case chargingStopped
    case staleGap
    case timestampOrder
    case currentEvidenceChanged
    case capacityChanged
    case profileChanged
    case manual

    fileprivate init(_ dto: MobileChargeEstimateResetReasonDto) {
        switch dto {
        case .sessionChanged: self = .sessionChanged
        case .chargingStopped: self = .chargingStopped
        case .staleGap: self = .staleGap
        case .timestampOrder: self = .timestampOrder
        case .currentEvidenceChanged: self = .currentEvidenceChanged
        case .capacityChanged: self = .capacityChanged
        case .profileChanged: self = .profileChanged
        case .manual: self = .manual
        }
    }
}

public struct ChargeEstimateDuration: Equatable, Hashable, Sendable {
    public let milliseconds: UInt64

    fileprivate init(_ dto: MobileDurationDto) {
        self.milliseconds = dto.milliseconds
    }

    fileprivate var displayText: String {
        let minutes = milliseconds / 60_000
        if minutes == 0 { return pevLocalizedText("charge.estimate.duration.under_minute") }
        let hours = minutes / 60
        return hours == 0
            ? pevLocalizedText("charge.estimate.duration.minutes", Int64(minutes))
            : pevLocalizedText("charge.estimate.duration.hours_minutes", Int64(hours), Int64(minutes % 60))
    }
}

public struct ChargeCurrentRateSummary: Equatable, Hashable, Sendable {
    public let meanMilliamps: UInt32
    public let minimumMilliamps: UInt32
    public let maximumMilliamps: UInt32
    public let variabilityPermille: UInt16

    fileprivate init(_ dto: MobileCurrentRateSummaryDto) {
        self.meanMilliamps = dto.meanMilliamps
        self.minimumMilliamps = dto.minimumMilliamps
        self.maximumMilliamps = dto.maximumMilliamps
        self.variabilityPermille = dto.variabilityPermille
    }
}

public struct ChargeVoltageSagEstimate: Equatable, Hashable, Sendable {
    public let deltaMillivolts: Int32
    public let loadCurrent: BatteryCurrent
    public let loadCurrentSource: ReadbackSource
    public let loadCurrentQuality: ReadbackQuality
    public let loadCurrentVerification: VerificationState
    public let effectiveResistanceMilliohms: UInt32
    public let observations: UInt16
    public let confidence: ChargeEstimateConfidence
    public let calculatedAt: MonotonicMilliseconds
    public let validUntil: MonotonicMilliseconds

    fileprivate init(_ dto: MobileVoltageSagEstimateDto) {
        self.deltaMillivolts = dto.deltaMillivolts
        self.loadCurrent = dto.loadCurrent.value
        self.loadCurrentSource = ReadbackSource(dto.loadCurrent.source)
        self.loadCurrentQuality = ReadbackQuality(dto.loadCurrent.quality)
        self.loadCurrentVerification = VerificationState(dto.loadCurrent.verification)
        self.effectiveResistanceMilliohms = dto.effectiveResistanceMilliohms
        self.observations = dto.observations
        self.confidence = ChargeEstimateConfidence(dto.confidence)
        self.calculatedAt = MonotonicMilliseconds(dto.calculatedAt.milliseconds)
        self.validUntil = MonotonicMilliseconds(dto.validUntil.milliseconds)
    }

    public var detailReadback: ChargeVoltageSagReadback {
        ChargeVoltageSagReadback(
            voltage: RideUnits.voltageText(
                millivolts: abs(Int64(deltaMillivolts)),
                fractionDigits: 1
            ),
            current: loadCurrent.displayText,
            effectiveResistanceMilliohms: effectiveResistanceMilliohms
        )
    }
}

public struct ChargeVoltageSagReadback: Equatable, Hashable, Sendable {
    public let voltage: String
    public let current: String
    public let effectiveResistanceMilliohms: UInt32

    public init(voltage: String, current: String, effectiveResistanceMilliohms: UInt32) {
        self.voltage = voltage
        self.current = current
        self.effectiveResistanceMilliohms = effectiveResistanceMilliohms
    }
}

public enum ChargeEstimateDashboardDetail: Equatable, Hashable, Sendable {
    case standard(String)
    case voltageSag(ChargeVoltageSagEstimate, estimateDetail: String)
}

public struct ChargeEstimateDashboardPresentation: Equatable, Hashable, Sendable {
    public let metricValue: PevDashboardMetricValue
    public let detail: ChargeEstimateDashboardDetail
}

public struct ChargeTimeEstimate: Equatable, Hashable, Sendable {
    public let lower: ChargeEstimateDuration
    public let expected: ChargeEstimateDuration
    public let upper: ChargeEstimateDuration
    public let kind: ChargeEstimateKind
    public let confidence: ChargeEstimateConfidence
    public let currentRate: ChargeCurrentRateSummary
    public let batteryLevel: BatteryLevel
    public let batteryLevelBasis: BatteryLevelBasis
    public let batteryProfileID: UInt32?
    public let capacitySource: ChargeCapacitySource
    public let voltageSag: ChargeVoltageSagEstimate?
    public let calculatedAt: MonotonicMilliseconds
    public let validUntil: MonotonicMilliseconds

    fileprivate init(_ dto: MobileChargeTimeEstimateDto) {
        self.lower = ChargeEstimateDuration(dto.lower)
        self.expected = ChargeEstimateDuration(dto.expected)
        self.upper = ChargeEstimateDuration(dto.upper)
        self.kind = ChargeEstimateKind(dto.kind)
        self.confidence = ChargeEstimateConfidence(dto.confidence)
        self.currentRate = ChargeCurrentRateSummary(dto.currentRate)
        self.batteryLevel = dto.batteryLevel.value
        self.batteryLevelBasis = BatteryLevelBasis(dto.batteryLevelBasis)
        self.batteryProfileID = dto.batteryProfileId
        self.capacitySource = ChargeCapacitySource(dto.capacitySource)
        self.voltageSag = dto.voltageSag.map(ChargeVoltageSagEstimate.init)
        self.calculatedAt = MonotonicMilliseconds(dto.calculatedAt.milliseconds)
        self.validUntil = MonotonicMilliseconds(dto.validUntil.milliseconds)
    }
}

public struct ChargeEstimateState: Equatable, Hashable, Sendable {
    public let kind: ChargeEstimateStateKind
    public let estimate: ChargeTimeEstimate?
    public let voltageSag: ChargeVoltageSagEstimate?
    public let unavailableReason: ChargeEstimateUnavailableReason?
    public let error: ChargeEstimateError?
    public let resetReason: ChargeEstimateResetReason?
    public let samples: UInt16
    public let observedFor: ChargeEstimateDuration

    init(_ dto: MobileChargeEstimateStateDto) {
        self.voltageSag = dto.voltageSag.map(ChargeVoltageSagEstimate.init)
        self.resetReason = dto.resetReason.map(ChargeEstimateResetReason.init)

        var kind: ChargeEstimateStateKind
        var estimate: ChargeTimeEstimate?
        var unavailableReason: ChargeEstimateUnavailableReason?
        var error: ChargeEstimateError?
        var samples: UInt16 = 0
        var observedForMilliseconds: UInt64 = 0

        switch dto.phase {
        case .full:
            kind = .full
        case .balancing:
            kind = .balancing
        case .collectingSamples(let phaseSamples, let phaseObservedFor):
            kind = .collectingSamples
            samples = phaseSamples
            observedForMilliseconds = phaseObservedFor.milliseconds
        case .available(let phaseEstimate):
            kind = .available
            estimate = ChargeTimeEstimate(phaseEstimate)
        case .unavailable(let phaseReason):
            kind = .unavailable
            unavailableReason = ChargeEstimateUnavailableReason(phaseReason)
        case .stale:
            kind = .stale
        case .failed(let phaseError):
            kind = .failed
            error = ChargeEstimateError(phaseError)
        }

        self.kind = kind
        self.estimate = estimate
        self.unavailableReason = unavailableReason
        self.error = error
        self.samples = samples
        self.observedFor = ChargeEstimateDuration(MobileDurationDto(milliseconds: observedForMilliseconds))
    }

    #if DEBUG && targetEnvironment(simulator)
        /// Maps representative rendering input through the existing DTO adapter for explicit Simulator UI fixtures.
        public static func withPresentationFixture(_ dto: MobileChargeEstimateStateDto) -> Self {
            Self(dto)
        }
    #endif

    static var missingProfile: Self {
        Self(
            MobileChargeEstimateStateDto(
                phase: .unavailable(reason: .capacityMissing),
                voltageSag: nil,
                resetReason: nil
            ))
    }

    public var displayValue: String {
        switch kind {
        case .full: pevLocalizedText("charge.estimate.value.full")
        case .balancing: pevLocalizedText("charge.estimate.value.balancing")
        case .available:
            estimate?.expected.displayText ?? pevLocalizedText("metric.availability.unavailable")
        case .collectingSamples:
            pevLocalizedText("charge.estimate.value.collecting")
        case .stale:
            pevLocalizedText("charge.estimate.value.stale")
        case .unavailable:
            pevLocalizedText("metric.availability.unavailable")
        case .failed:
            pevLocalizedText("charge.estimate.value.failed")
        }
    }

    public var displayDetail: String {
        switch kind {
        case .full: return pevLocalizedText("charge.estimate.value.full")
        case .balancing: return pevLocalizedText("charge.estimate.value.balancing")
        case .available:
            guard let estimate else { return pevLocalizedText("charge.estimate.detail.unavailable") }
            return pevLocalizedText(
                "charge.estimate.detail.available",
                estimate.kind.displayText,
                estimate.confidence.displayText
            )
        case .collectingSamples:
            return samples == 1
                ? pevLocalizedText("charge.estimate.detail.collecting.singular")
                : pevLocalizedText("charge.estimate.detail.collecting.plural", Int64(samples))
        case .stale:
            return pevLocalizedText("charge.estimate.detail.stale")
        case .unavailable:
            return unavailableReason?.displayText ?? pevLocalizedText("charge.estimate.detail.unavailable")
        case .failed:
            return pevLocalizedText("charge.estimate.detail.failed")
        }
    }

    public var dashboardPresentation: ChargeEstimateDashboardPresentation {
        ChargeEstimateDashboardPresentation(
            metricValue: kind.dashboardMetricValue(display: displayValue),
            detail: voltageSag.map { .voltageSag($0, estimateDetail: displayDetail) }
                ?? .standard(displayDetail)
        )
    }
}

public struct ChargeEstimateProfile: Equatable, Hashable, Sendable {
    public let sessionID: UInt64
    public let profileID: UInt32
    public let capacityMilliampHours: UInt32
    public let capacitySource: ChargeCapacitySource
    public let verification: VerificationState
    /// Independent charge-flow/polarity evidence; keep unverified until LIBCU-521 closes.
    public let chargeFlowVerification: VerificationState

    public init(
        sessionID: UInt64,
        profileID: UInt32,
        capacityMilliampHours: UInt32,
        capacitySource: ChargeCapacitySource,
        verification: VerificationState,
        chargeFlowVerification: VerificationState
    ) {
        self.sessionID = sessionID
        self.profileID = profileID
        self.capacityMilliampHours = capacityMilliampHours
        self.capacitySource = capacitySource
        self.verification = verification
        self.chargeFlowVerification = chargeFlowVerification
    }

    var dto: MobileChargeProfileDto {
        MobileChargeProfileDto(
            sessionId: sessionID,
            profileId: profileID,
            capacityMilliampHours: capacityMilliampHours,
            capacitySource: capacitySource.dto,
            verification: verification.dto,
            chargeFlowVerification: chargeFlowVerification.dto
        )
    }
}

extension ChargeEstimateKind {
    fileprivate var displayText: String {
        switch self {
        case .atPresentCurrent: pevLocalizedText("charge.estimate.kind.present_current")
        case .profileBackedTimeToFull: pevLocalizedText("charge.estimate.kind.profile_backed")
        case .observedTaperTimeToFull: pevLocalizedText("charge.estimate.kind.observed_taper")
        case .observedProgressTimeToFull: pevLocalizedText("charge.estimate.kind.observed_progress")
        }
    }
}

extension ChargeEstimateConfidence {
    fileprivate var displayText: String {
        switch self {
        case .low: pevLocalizedText("charge.estimate.confidence.low")
        case .medium: pevLocalizedText("charge.estimate.confidence.medium")
        case .high: pevLocalizedText("charge.estimate.confidence.high")
        }
    }
}

public struct FaultHistoryEntry: Equatable, Hashable, Sendable {
    public let code: FaultCode
    public let source: ReadbackSource
    public let quality: ReadbackQuality
    public let verification: VerificationState

    public init(
        code: FaultCode,
        source: ReadbackSource,
        quality: ReadbackQuality,
        verification: VerificationState
    ) {
        self.code = code
        self.source = source
        self.quality = quality
        self.verification = verification
    }

    fileprivate init(_ dto: MobileFaultHistoryEntryDto) {
        self.code = FaultCode(dto.code)
        self.source = ReadbackSource(dto.source)
        self.quality = ReadbackQuality(dto.quality)
        self.verification = VerificationState(dto.verification)
    }
}

public struct FaultHistoryReadback: Equatable, Hashable, Sendable {
    public let availability: ReadbackAvailability
    public let lastFault: FaultHistoryEntry?
    public let sinceDistance: Distance?

    private init(
        availability: ReadbackAvailability,
        lastFault: FaultHistoryEntry?,
        sinceDistance: Distance?
    ) {
        self.availability = availability
        self.lastFault = lastFault
        self.sinceDistance = sinceDistance
    }

    public static func unavailable() -> Self {
        Self(availability: .unavailable, lastFault: nil, sinceDistance: nil)
    }

    public static func unsupported() -> Self {
        Self(availability: .unsupported, lastFault: nil, sinceDistance: nil)
    }

    public static func noFaultSince(_ sinceDistance: Distance) -> Self {
        Self(availability: .available, lastFault: nil, sinceDistance: sinceDistance)
    }

    public static func faultSince(
        _ lastFault: FaultHistoryEntry,
        sinceDistance: Distance? = nil
    ) -> Self {
        Self(
            availability: .available,
            lastFault: lastFault,
            sinceDistance: sinceDistance
        )
    }

    init(_ dto: MobileFaultHistoryReadbackDto) {
        let availability = ReadbackAvailability(dto.availability)
        let lastFault = dto.lastFault.map(FaultHistoryEntry.init)
        let sinceDistance = dto.sinceDistance?.value

        switch availability {
        case .available where lastFault == nil && sinceDistance == nil:
            self = .unavailable()
        case .available:
            self.init(
                availability: availability,
                lastFault: lastFault,
                sinceDistance: sinceDistance
            )
        case .unavailable:
            self = .unavailable()
        case .unsupported:
            self = .unsupported()
        }
    }
}

public enum LightState: Equatable, Hashable, Sendable {
    case off
    case on
    case strobe

    fileprivate init(_ dto: MobileLightStateDto) {
        switch dto {
        case .off:
            self = .off
        case .on:
            self = .on
        case .strobe:
            self = .strobe
        }
    }

    fileprivate var dto: MobileLightStateDto {
        switch self {
        case .off: .off
        case .on: .on
        case .strobe: .strobe
        }
    }
}

public enum TelemetryPowerPresentation: Equatable, Hashable, Sendable {
    case calculatedPackCurrent(Power)
    case calculated(Power)
    case estimated(Power)
    case reported(Power)
    case unavailable

    public var power: Power? {
        switch self {
        case .calculatedPackCurrent(let power), .calculated(let power), .estimated(let power), .reported(let power):
            power
        case .unavailable:
            nil
        }
    }

    public var metricValue: PevDashboardMetricValue {
        guard let power else { return .unavailable }
        let text = RideUnits.powerText(
            milliwatts: power.value,
            fractionDigits: telemetryPowerFractionDigits(fromMilliwatts: power.value)
        )
        return .available(display: text, accessibility: text)
    }
}

private func telemetryPowerFractionDigits<T: BinaryInteger>(fromMilliwatts value: T) -> Int {
    abs(Int64(value)) < 1_000_000 ? 2 : 1
}

public enum TelemetryPackVoltageDetail: Equatable, Hashable, Sendable {
    case unavailable
    case voltageSag(ChargeVoltageSagEstimate)
    case sagUnavailable
}

public struct TelemetrySnapshot: Equatable, Hashable, Sendable {
    public let at: MonotonicMilliseconds?
    public let speed: Speed?
    public let speedObservedAt: MonotonicMilliseconds?
    public let speedSource: ReadbackSource?
    public let speedQuality: ReadbackQuality?
    public let operatingState: RideOperatingState
    public let vescOperatingMode: VescRideOperatingMode?
    public let vescWarning: VescRideWarning?
    public let rideWarningSeverity: MobileHorizonWarningSeverityDto?
    public let vescStopReason: VescRideStopReason?
    /// E-bike assist level exactly as reported by the active protocol, without an inferred maximum.
    public let ebikeAssistLevel: UInt8?
    public let ebikeAssistLevelObservedAt: MonotonicMilliseconds?
    public let ebikeAssistLevelSource: ReadbackSource?
    public let ebikeAssistLevelQuality: ReadbackQuality?
    public let voltage: Voltage?
    public let batteryCurrent: BatteryCurrent?
    public let batteryCurrentObservedAt: MonotonicMilliseconds?
    public let voltageObservedAt: MonotonicMilliseconds?
    public let pwmObservedAt: MonotonicMilliseconds?
    public let motorCurrent: PhaseCurrent?
    public let power: Power?
    public let powerDomain: MobilePowerMeasurementDomainDto
    public let powerObservedAt: MonotonicMilliseconds?
    /// Raw controller-reported power kept separate from a calculated dashboard candidate.
    public let reportedPowerFallback: Power?
    public let reportedPowerFallbackObservedAt: MonotonicMilliseconds?
    public let powerFlow: PowerFlowDirection?
    public let voltageSag: VoltageDelta?
    public let controllerTemperature: Temperature?
    public let controllerTemperatureObservedAt: MonotonicMilliseconds?
    public let controllerTemperatureSource: ReadbackSource?
    public let controllerTemperatureQuality: ReadbackQuality?
    public let motorTemperature: Temperature?
    public let motorTemperatureObservedAt: MonotonicMilliseconds?
    public let motorTemperatureSource: ReadbackSource?
    public let motorTemperatureQuality: ReadbackQuality?
    public let batteryTemperature: Temperature?
    public let batteryTemperatureObservedAt: MonotonicMilliseconds?
    public let batteryTemperatureSource: ReadbackSource?
    public let batteryTemperatureQuality: ReadbackQuality?
    public let pwm: DutyCycle?
    public let distance: Distance?
    public let tripDistance: Distance?
    public let limpHomeRange: Distance?
    public let pitch: Angle?
    public let balanceAngle: Angle?
    public let roll: Angle?
    public let footpad: FootpadTelemetry?
    public let footpadContactObservedAt: MonotonicMilliseconds?
    public let footpadAdc1ObservedAt: MonotonicMilliseconds?
    public let footpadAdc2ObservedAt: MonotonicMilliseconds?
    public let packCapacityWh: UInt32?
    public let batteryLevelReported: BatteryLevel?
    public let batteryLevelReportedObservedAt: MonotonicMilliseconds?
    public let batteryLevelEstimated: BatteryLevel?
    public let batteryLevelEstimatedObservedAt: MonotonicMilliseconds?
    public let chargeMode: ChargeMode?
    public let chargeEstimate: ChargeEstimateState?
    public let riderDashboardProjection: RiderDashboardProjection

    public init(
        at: MonotonicMilliseconds? = nil,
        speed: Speed? = nil,
        speedObservedAt: MonotonicMilliseconds? = nil,
        speedSource: ReadbackSource? = nil,
        speedQuality: ReadbackQuality? = nil,
        operatingState: RideOperatingState = .unknown,
        vescOperatingMode: VescRideOperatingMode? = nil,
        vescWarning: VescRideWarning? = nil,
        rideWarningSeverity: MobileHorizonWarningSeverityDto? = nil,
        vescStopReason: VescRideStopReason? = nil,
        ebikeAssistLevel: UInt8? = nil,
        ebikeAssistLevelObservedAt: MonotonicMilliseconds? = nil,
        ebikeAssistLevelSource: ReadbackSource? = nil,
        ebikeAssistLevelQuality: ReadbackQuality? = nil,
        voltage: Voltage? = nil,
        batteryCurrent: BatteryCurrent? = nil,
        batteryCurrentObservedAt: MonotonicMilliseconds? = nil,
        voltageObservedAt: MonotonicMilliseconds? = nil,
        pwmObservedAt: MonotonicMilliseconds? = nil,
        motorCurrent: PhaseCurrent? = nil,
        power: Power? = nil,
        powerDomain: MobilePowerMeasurementDomainDto = .unknown,
        powerObservedAt: MonotonicMilliseconds? = nil,
        reportedPowerFallback: Power? = nil,
        reportedPowerFallbackObservedAt: MonotonicMilliseconds? = nil,
        powerFlow: PowerFlowDirection? = nil,
        voltageSag: VoltageDelta? = nil,
        controllerTemperature: Temperature? = nil,
        controllerTemperatureObservedAt: MonotonicMilliseconds? = nil,
        controllerTemperatureSource: ReadbackSource? = nil,
        controllerTemperatureQuality: ReadbackQuality? = nil,
        motorTemperature: Temperature? = nil,
        motorTemperatureObservedAt: MonotonicMilliseconds? = nil,
        motorTemperatureSource: ReadbackSource? = nil,
        motorTemperatureQuality: ReadbackQuality? = nil,
        batteryTemperature: Temperature? = nil,
        batteryTemperatureObservedAt: MonotonicMilliseconds? = nil,
        batteryTemperatureSource: ReadbackSource? = nil,
        batteryTemperatureQuality: ReadbackQuality? = nil,
        pwm: DutyCycle? = nil,
        distance: Distance? = nil,
        tripDistance: Distance? = nil,
        limpHomeRange: Distance? = nil,
        pitch: Angle? = nil,
        balanceAngle: Angle? = nil,
        roll: Angle? = nil,
        footpad: FootpadTelemetry? = nil,
        footpadContactObservedAt: MonotonicMilliseconds? = nil,
        footpadAdc1ObservedAt: MonotonicMilliseconds? = nil,
        footpadAdc2ObservedAt: MonotonicMilliseconds? = nil,
        packCapacityWh: UInt32? = nil,
        batteryLevelReported: BatteryLevel? = nil,
        batteryLevelReportedObservedAt: MonotonicMilliseconds? = nil,
        batteryLevelEstimated: BatteryLevel? = nil,
        batteryLevelEstimatedObservedAt: MonotonicMilliseconds? = nil,
        chargeMode: ChargeMode? = nil,
        chargeEstimate: ChargeEstimateState? = nil,
        riderDashboardProjection: RiderDashboardProjection? = nil
    ) {
        self.at = at
        self.speed = speed
        self.speedObservedAt = speedObservedAt
        self.speedSource = speedSource
        self.speedQuality = speedQuality
        self.operatingState = operatingState
        self.vescOperatingMode = vescOperatingMode
        self.vescWarning = vescWarning
        self.rideWarningSeverity = rideWarningSeverity
        self.vescStopReason = vescStopReason
        self.ebikeAssistLevel = ebikeAssistLevel
        self.ebikeAssistLevelObservedAt = ebikeAssistLevelObservedAt
        self.ebikeAssistLevelSource = ebikeAssistLevelSource
        self.ebikeAssistLevelQuality = ebikeAssistLevelQuality
        self.voltage = voltage
        self.batteryCurrent = batteryCurrent
        self.batteryCurrentObservedAt = batteryCurrentObservedAt
        self.voltageObservedAt = voltageObservedAt
        self.pwmObservedAt = pwmObservedAt
        self.motorCurrent = motorCurrent
        self.power = power
        self.powerDomain = powerDomain
        self.powerObservedAt = powerObservedAt
        self.reportedPowerFallback = reportedPowerFallback
        self.reportedPowerFallbackObservedAt = reportedPowerFallbackObservedAt
        self.powerFlow = powerFlow
        self.voltageSag = voltageSag
        self.controllerTemperature = controllerTemperature
        self.controllerTemperatureObservedAt = controllerTemperatureObservedAt
        self.controllerTemperatureSource = controllerTemperatureSource
        self.controllerTemperatureQuality = controllerTemperatureQuality
        self.motorTemperature = motorTemperature
        self.motorTemperatureObservedAt = motorTemperatureObservedAt
        self.motorTemperatureSource = motorTemperatureSource
        self.motorTemperatureQuality = motorTemperatureQuality
        self.batteryTemperature = batteryTemperature
        self.batteryTemperatureObservedAt = batteryTemperatureObservedAt
        self.batteryTemperatureSource = batteryTemperatureSource
        self.batteryTemperatureQuality = batteryTemperatureQuality
        self.pwm = pwm
        self.distance = distance
        self.tripDistance = tripDistance
        self.limpHomeRange = limpHomeRange
        self.pitch = pitch
        self.balanceAngle = balanceAngle
        self.roll = roll
        self.footpad = footpad
        self.footpadContactObservedAt = footpadContactObservedAt
        self.footpadAdc1ObservedAt = footpadAdc1ObservedAt
        self.footpadAdc2ObservedAt = footpadAdc2ObservedAt
        self.packCapacityWh = packCapacityWh
        self.batteryLevelReported = batteryLevelReported
        self.batteryLevelReportedObservedAt = batteryLevelReportedObservedAt
        self.batteryLevelEstimated = batteryLevelEstimated
        self.batteryLevelEstimatedObservedAt = batteryLevelEstimatedObservedAt
        self.chargeMode = chargeMode
        self.chargeEstimate = chargeEstimate
        self.riderDashboardProjection =
            riderDashboardProjection
            ?? mobileRiderDashboardProjectionForValues(
                values: MobileRiderDashboardValuesDto(
                    operatingState: operatingState,
                    batteryLevelReported: batteryLevelReported,
                    batteryLevelEstimated: batteryLevelEstimated,
                    voltage: voltage,
                    batteryCurrent: batteryCurrent,
                    reportedPower: power,
                    controllerTemperature: controllerTemperature,
                    motorTemperature: motorTemperature,
                    batteryTemperature: batteryTemperature,
                    pwm: pwm,
                    limpHomeRange: limpHomeRange
                ))
    }

    public init(_ dto: MobileTelemetrySnapshotDto) {
        self.init(dto, chargeEstimate: nil)
    }

    init(_ dto: MobileTelemetrySnapshotDto, chargeEstimate: ChargeEstimateState?) {
        self.init(
            at: dto.atMs.map { MonotonicMilliseconds($0.milliseconds) },
            speed: dto.speed?.value,
            speedObservedAt: dto.speedObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            speedSource: dto.speed.map { ReadbackSource($0.source) },
            speedQuality: dto.speed.map { ReadbackQuality($0.quality) },
            operatingState: dto.operatingState,
            vescOperatingMode: dto.vescOperatingMode.map(VescRideOperatingMode.init),
            vescWarning: dto.vescWarning.map(VescRideWarning.init),
            rideWarningSeverity: dto.rideWarningSeverity,
            vescStopReason: dto.vescStopReason.map(VescRideStopReason.init),
            ebikeAssistLevel: dto.ebikeAssistLevel.flatMap { reading in
                reading.source == .reported ? reading.value.value : nil
            },
            ebikeAssistLevelObservedAt: dto.ebikeAssistLevelObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            ebikeAssistLevelSource: dto.ebikeAssistLevel.map { ReadbackSource($0.source) },
            ebikeAssistLevelQuality: dto.ebikeAssistLevel.map { ReadbackQuality($0.quality) },
            voltage: dto.voltage?.value,
            batteryCurrent: dto.batteryCurrent?.value,
            batteryCurrentObservedAt: dto.batteryCurrentObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            voltageObservedAt: dto.voltageObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            pwmObservedAt: dto.pwmObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            motorCurrent: dto.motorCurrent?.value,
            power: dto.power?.value,
            powerDomain: dto.powerDomain,
            powerObservedAt: dto.powerObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            reportedPowerFallback: dto.power.flatMap {
                dto.powerDomain == .batteryPack && $0.source == .reported ? $0.value : nil
            },
            reportedPowerFallbackObservedAt: dto.powerDomain == .batteryPack && dto.power?.source == .reported
                ? dto.powerObservedAtMs.map { MonotonicMilliseconds($0.milliseconds) } : nil,
            powerFlow: dto.powerFlow,
            voltageSag: chargeEstimate?.voltageSag.map {
                VoltageDelta(value: $0.deltaMillivolts)
            } ?? dto.voltageSag?.value,
            controllerTemperature: dto.controllerTemperature?.value,
            controllerTemperatureObservedAt: dto.controllerTemperatureObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            controllerTemperatureSource: dto.controllerTemperature.map { ReadbackSource($0.source) },
            controllerTemperatureQuality: dto.controllerTemperature.map { ReadbackQuality($0.quality) },
            motorTemperature: dto.motorTemperature?.value,
            motorTemperatureObservedAt: dto.motorTemperatureObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            motorTemperatureSource: dto.motorTemperature.map { ReadbackSource($0.source) },
            motorTemperatureQuality: dto.motorTemperature.map { ReadbackQuality($0.quality) },
            batteryTemperature: dto.batteryTemperature?.value,
            batteryTemperatureObservedAt: dto.batteryTemperatureObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            batteryTemperatureSource: dto.batteryTemperature.map { ReadbackSource($0.source) },
            batteryTemperatureQuality: dto.batteryTemperature.map { ReadbackQuality($0.quality) },
            pwm: dto.pwm,
            distance: dto.distance?.value,
            tripDistance: dto.tripDistance?.value,
            limpHomeRange: dto.limpHomeRange?.value,
            pitch: dto.pitch?.value,
            balanceAngle: dto.balanceAngle?.value,
            roll: dto.roll?.value,
            footpad: dto.footpad.map(FootpadTelemetry.init),
            footpadContactObservedAt: dto.footpadContactObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            footpadAdc1ObservedAt: dto.footpadAdc1ObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            footpadAdc2ObservedAt: dto.footpadAdc2ObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            packCapacityWh: dto.packCapacityWh,
            batteryLevelReported: dto.batteryLevelReported?.value,
            batteryLevelReportedObservedAt: dto.batteryLevelReportedObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            batteryLevelEstimated: dto.batteryLevelEstimated?.value,
            batteryLevelEstimatedObservedAt: dto.batteryLevelEstimatedObservedAtMs.map {
                MonotonicMilliseconds($0.milliseconds)
            },
            chargeMode: dto.chargeMode.map { ChargeMode($0.value) },
            chargeEstimate: chargeEstimate,
            riderDashboardProjection: mobileRiderDashboardProjection(snapshot: dto)
        )
    }

    public var packVoltageMetricValue: PevDashboardMetricValue {
        for case .packVoltage(let voltage) in riderDashboardProjection.dashboardMetrics {
            guard let voltage else { return .unavailable }
            let text = RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1)
            return .available(display: text, accessibility: text)
        }
        return .unavailable
    }

    public var packVoltageDetail: TelemetryPackVoltageDetail {
        guard voltage != nil else { return .unavailable }
        return chargeEstimate?.voltageSag.map(TelemetryPackVoltageDetail.voltageSag)
            ?? .sagUnavailable
    }

    public var thermalMetricValue: PevDashboardMetricValue {
        for case .thermal(let readback) in riderDashboardProjection.dashboardMetrics {
            guard let readback else { return .unavailable }
            let text = RideUnits.temperatureText(millicelsius: readback.maximum.value, fractionDigits: 0)
            return .available(display: text, accessibility: text)
        }
        return .unavailable
    }

    public var thermalReadback: TelemetryThermalReadback {
        for case .thermal(let readback) in riderDashboardProjection.dashboardMetrics {
            guard let readback else { return .unavailable }
            return TelemetryThermalReadback(
                controller: readback.controller,
                motor: readback.motor,
                battery: readback.battery
            )
        }
        return .unavailable
    }

    public var powerPresentation: TelemetryPowerPresentation {
        for case .power(let power, let source) in riderDashboardProjection.dashboardMetrics {
            guard let power, let source else { return .unavailable }
            return switch source {
            case .calculatedPackCurrent: .calculatedPackCurrent(power)
            case .calculated: .calculated(power)
            case .estimated: .estimated(power)
            case .reported: .reported(power)
            }
        }
        return .unavailable
    }
}

public enum TelemetryThermalReadback: Equatable, Hashable, Sendable {
    case controller(String)
    case motor(String)
    case battery(String)
    case controllerMotor(controller: String, motor: String)
    case controllerBattery(controller: String, battery: String)
    case motorBattery(motor: String, battery: String)
    case all(controller: String, motor: String, battery: String)
    case unavailable

    fileprivate init(
        controller: Temperature?,
        motor: Temperature?,
        battery: Temperature?
    ) {
        let controller = controller.map(telemetryTemperatureText)
        let motor = motor.map(telemetryTemperatureText)
        let battery = battery.map(telemetryTemperatureText)

        switch (controller, motor, battery) {
        case (.some(let controller), .some(let motor), .some(let battery)):
            self = .all(controller: controller, motor: motor, battery: battery)
        case (.some(let controller), .some(let motor), nil):
            self = .controllerMotor(controller: controller, motor: motor)
        case (.some(let controller), nil, .some(let battery)):
            self = .controllerBattery(controller: controller, battery: battery)
        case (nil, .some(let motor), .some(let battery)):
            self = .motorBattery(motor: motor, battery: battery)
        case (.some(let controller), nil, nil):
            self = .controller(controller)
        case (nil, .some(let motor), nil):
            self = .motor(motor)
        case (nil, nil, .some(let battery)):
            self = .battery(battery)
        case (nil, nil, nil):
            self = .unavailable
        }
    }
}

private func telemetryTemperatureText(_ temperature: Temperature) -> String {
    RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 0)
}

public enum FootpadContactState: Equatable, Hashable, Sendable {
    case none
    case left
    case right
    case both

    fileprivate init(_ state: MobileFootpadContactState) {
        switch state {
        case .none:
            self = .none
        case .left:
            self = .left
        case .right:
            self = .right
        case .both:
            self = .both
        }
    }

    fileprivate var displayText: String {
        switch self {
        case .none:
            pevLocalizedText("footpad.contact.none")
        case .left:
            pevLocalizedText("footpad.contact.left")
        case .right:
            pevLocalizedText("footpad.contact.right")
        case .both:
            pevLocalizedText("footpad.contact.both")
        }
    }
}

public struct FootpadTelemetry: Equatable, Hashable, Sendable {
    public let state: UInt8
    public let contactState: FootpadContactState?
    public let adc1Milliunits: Int32?
    public let adc2Milliunits: Int32?
    public let adc1ScaleMaxMilliunits: UInt16?
    public let adc2ScaleMaxMilliunits: UInt16?

    public init(
        state: UInt8,
        contactState: FootpadContactState? = nil,
        adc1Milliunits: Int32? = nil,
        adc2Milliunits: Int32? = nil,
        adc1ScaleMaxMilliunits: UInt16? = nil,
        adc2ScaleMaxMilliunits: UInt16? = nil
    ) {
        self.state = state
        self.contactState = contactState
        self.adc1Milliunits = adc1Milliunits
        self.adc2Milliunits = adc2Milliunits
        self.adc1ScaleMaxMilliunits = adc1ScaleMaxMilliunits
        self.adc2ScaleMaxMilliunits = adc2ScaleMaxMilliunits
    }

    fileprivate init(_ dto: MobileFootpadTelemetryDto) {
        self.init(
            state: dto.state,
            contactState: dto.contactState.map(FootpadContactState.init),
            adc1Milliunits: dto.adc1Milliunits,
            adc2Milliunits: dto.adc2Milliunits,
            adc1ScaleMaxMilliunits: dto.adc1ScaleMaxMilliunits,
            adc2ScaleMaxMilliunits: dto.adc2ScaleMaxMilliunits
        )
    }
}

extension FootpadTelemetry {
    public var adc1MetricValue: PevDashboardMetricValue {
        footpadMetricValue(adc1Milliunits)
    }

    public var adc2MetricValue: PevDashboardMetricValue {
        footpadMetricValue(adc2Milliunits)
    }

    public var stateDisplayText: String {
        contactState?.displayText ?? pevLocalizedText("footpad.state", Int64(state))
    }

    public var accessibilityValue: String {
        pevLocalizedText(
            "footpad.accessibility.summary",
            pevLocalizedText("footpad.adc1"),
            adc1MetricValue.accessibilityText,
            pevLocalizedText("footpad.adc2"),
            adc2MetricValue.accessibilityText,
            stateDisplayText
        )
    }

    public var summaryText: String {
        pevLocalizedText(
            "footpad.summary",
            stateDisplayText,
            footpadSummaryText(adc1MetricValue),
            footpadSummaryText(adc2MetricValue)
        )
    }
}

private func footpadSummaryText(_ metricValue: PevDashboardMetricValue) -> String {
    guard case .unavailable = metricValue else { return metricValue.displayText }
    return pevLocalizedText("footpad.unavailable")
}

private func footpadMetricValue(_ value: Int32?) -> PevDashboardMetricValue {
    guard let value else { return .unavailable }
    let displayText = RideUnits.decimalString(Double(value) / 1_000, fractionDigits: 2)
    return .available(
        display: displayText,
        accessibility: pevLocalizedText("footpad.available", displayText)
    )
}

public enum VescControllerState: Equatable, Hashable, Sendable {
    case armed
    case disarmed
    case unknown

    fileprivate init(_ dto: MobileVescControllerStateDto) {
        switch dto {
        case .armed:
            self = .armed
        case .disarmed:
            self = .disarmed
        case .unknown:
            self = .unknown
        }
    }
}

public enum VescRideOperatingMode: Equatable, Hashable, Sendable {
    case unknown
    case normal
    case darkride
    case handtest
    case flywheel

    fileprivate init(_ dto: MobileVescRideOperatingModeDto) {
        switch dto {
        case .unknown: self = .unknown
        case .normal: self = .normal
        case .darkride: self = .darkride
        case .handtest: self = .handtest
        case .flywheel: self = .flywheel
        }
    }
}

public enum VescRideWarning: Equatable, Hashable, Sendable {
    case none
    case lowVoltage
    case highVoltage
    case mosfetTemperature
    case motorTemperature
    case current
    case dutyPushback
    case speedPushback
    case temperaturePushback
    case wheelslip
    case sensors
    case lowBattery
    case error
    case bmsConnection
    case unknown

    public var isThermal: Bool {
        switch self {
        case .mosfetTemperature, .motorTemperature, .temperaturePushback:
            true
        case .none, .lowVoltage, .highVoltage, .current, .dutyPushback, .speedPushback,
            .wheelslip, .sensors, .lowBattery, .error, .bmsConnection, .unknown:
            false
        }
    }

    fileprivate init(_ dto: MobileVescRideWarningDto) {
        switch dto {
        case .none:
            self = .none
        case .lowVoltage:
            self = .lowVoltage
        case .highVoltage:
            self = .highVoltage
        case .mosfetTemperature:
            self = .mosfetTemperature
        case .motorTemperature:
            self = .motorTemperature
        case .current:
            self = .current
        case .dutyPushback:
            self = .dutyPushback
        case .speedPushback:
            self = .speedPushback
        case .temperaturePushback:
            self = .temperaturePushback
        case .wheelslip:
            self = .wheelslip
        case .sensors:
            self = .sensors
        case .lowBattery:
            self = .lowBattery
        case .error:
            self = .error
        case .bmsConnection:
            self = .bmsConnection
        case .unknown:
            self = .unknown
        }
    }
}

public enum VescRideStopReason: Equatable, Hashable, Sendable {
    case none
    case pitch
    case roll
    case switchHalf
    case switchFull
    case reverse
    case quickStop

    fileprivate init(_ dto: MobileVescRideStopReasonDto) {
        switch dto {
        case .none: self = .none
        case .pitch: self = .pitch
        case .roll: self = .roll
        case .switchHalf: self = .switchHalf
        case .switchFull: self = .switchFull
        case .reverse: self = .reverse
        case .quickStop: self = .quickStop
        }
    }
}

/// Canonical physical type projected by the shared Rust device owner.
public typealias VehicleKind = MobileVehicleKindDto
/// Installed VESC application evidence, independent from the physical type.
public typealias VescApplication = MobileVescApplicationDiscoveryDto

public enum VescBatteryDetail: Equatable, Hashable, Sendable {
    case reported(level: BatteryLevel, current: BatteryCurrent?)
    case estimated(level: BatteryLevel, current: BatteryCurrent?)
    case unavailable(current: BatteryCurrent?)
}

public enum VescBatteryReadback: Equatable, Hashable, Sendable {
    case reported(level: String, current: String?)
    case estimated(level: String, current: String?)
    case unavailable(current: String?)
}

public enum VescMotorCurrentDetail: Equatable, Hashable, Sendable {
    case available(powerFlow: PowerFlowDirection?)
    case unavailable
}

public enum VescBoardOrientation: Equatable, Hashable, Sendable {
    case noseDown
    case level
    case noseUp
}

public enum VescBoardAngleDetail: Equatable, Hashable, Sendable {
    case available(orientation: VescBoardOrientation, balanceAngle: Angle?)
    case unavailable
}

public enum VescBoardAngleReadback: Equatable, Hashable, Sendable {
    case available(orientation: VescBoardOrientation, balanceAngle: String?)
    case unavailable
}

public enum VescControllerTemperatureDetail: Equatable, Hashable, Sendable {
    case available(motorTemperature: Temperature)
    case unavailable
}

public enum VescControllerTemperatureReadback: Equatable, Hashable, Sendable {
    case available(motorTemperature: String)
    case unavailable
}

public enum VescRideDashboardSupport: Equatable, Hashable, Sendable {
    case telemetryStale(elapsed: MonotonicMilliseconds)
    case dutyHeadroom(metricValue: PevDashboardMetricValue, progress: Double)
    case telemetryPending
    case none
}

public struct VescRideSnapshot: Equatable, Hashable, Sendable {
    public static let defaultTitle = "VESC"

    public let title: String
    public let vehicleKind: VehicleKind
    public let application: VescApplication
    public let controllerState: VescControllerState
    public let operatingState: RideOperatingState
    public let operatingMode: VescRideOperatingMode
    public let warning: VescRideWarning
    public let stopReason: VescRideStopReason
    public let boardSpeed: Speed?
    public let speedObservedAt: MonotonicMilliseconds?
    /// Trip shown on the ride screen. Refloat and catalog boards prefer reported board trip with route fallback, Backfire uses board trip, and generic VESC uses the current logical ride route.
    public let tripDistance: Distance?
    /// Board lifetime distance when the connected protocol publishes one.
    public let odometer: Distance?
    /// Rust-owned recording duration, excluding pauses and interruptions.
    public let rideDuration: MonotonicMilliseconds?
    public let dutyCycle: DutyCycle?
    public let dutyHeadroom: BatteryLevel?
    public let dutyHeadroomApplicability: EucRideMetricApplicability
    public let batteryVoltage: Voltage?
    public let batteryLevelReported: BatteryLevel?
    public let batteryLevelEstimated: BatteryLevel?
    public let batteryCurrent: BatteryCurrent?
    public let powerFlow: PowerFlowDirection?
    public let motorCurrent: PhaseCurrent?
    public let boardAngle: Angle?
    public let balanceAngle: Angle?
    public let roll: Angle?
    public let controllerTemperature: Temperature?
    public let motorTemperature: Temperature?
    public let footpad: FootpadTelemetry?
    public let lastUpdate: MonotonicMilliseconds?
    /// Phone-drive and drivetrain controls belong to a VESC controller.
    public let isVescProtocol: Bool

    public init(
        title: String,
        vehicleKind: VehicleKind,
        application: VescApplication,
        controllerState: VescControllerState,
        operatingState: RideOperatingState = .unknown,
        operatingMode: VescRideOperatingMode = .unknown,
        warning: VescRideWarning = .unknown,
        stopReason: VescRideStopReason = .none,
        boardSpeed: Speed? = nil,
        speedObservedAt: MonotonicMilliseconds? = nil,
        tripDistance: Distance? = nil,
        odometer: Distance? = nil,
        rideDuration: MonotonicMilliseconds? = nil,
        dutyCycle: DutyCycle? = nil,
        dutyHeadroom: BatteryLevel? = nil,
        dutyHeadroomApplicability: EucRideMetricApplicability = .unavailable,
        batteryVoltage: Voltage? = nil,
        batteryLevelReported: BatteryLevel? = nil,
        batteryLevelEstimated: BatteryLevel? = nil,
        batteryCurrent: BatteryCurrent? = nil,
        powerFlow: PowerFlowDirection? = nil,
        motorCurrent: PhaseCurrent? = nil,
        boardAngle: Angle? = nil,
        balanceAngle: Angle? = nil,
        roll: Angle? = nil,
        controllerTemperature: Temperature? = nil,
        motorTemperature: Temperature? = nil,
        footpad: FootpadTelemetry? = nil,
        lastUpdate: MonotonicMilliseconds? = nil,
        isVescProtocol: Bool = true
    ) {
        self.title = title
        self.vehicleKind = vehicleKind
        self.application = application
        self.controllerState = controllerState
        self.operatingState = operatingState
        self.operatingMode = operatingMode
        self.warning = warning
        self.stopReason = stopReason
        self.boardSpeed = boardSpeed
        self.speedObservedAt = speedObservedAt
        self.tripDistance = tripDistance
        self.odometer = odometer
        self.rideDuration = rideDuration
        self.dutyCycle = dutyCycle
        self.dutyHeadroom = dutyHeadroom
        self.dutyHeadroomApplicability = dutyHeadroom == nil ? dutyHeadroomApplicability : .available
        self.batteryVoltage = batteryVoltage
        self.batteryLevelReported = batteryLevelReported
        self.batteryLevelEstimated = batteryLevelEstimated
        self.batteryCurrent = batteryCurrent
        self.powerFlow = powerFlow
        self.motorCurrent = motorCurrent
        self.boardAngle = boardAngle
        self.balanceAngle = balanceAngle
        self.roll = roll
        self.controllerTemperature = controllerTemperature
        self.motorTemperature = motorTemperature
        self.footpad = footpad
        self.lastUpdate = lastUpdate
        self.isVescProtocol = isVescProtocol
    }

    public init?(
        displayState: RideDisplayState,
        title: String?,
        identity: MobileDeviceIdentityDto? = nil,
        connectedPlatformIdentifier: String? = nil
    ) {
        let telemetry = displayState.telemetry ?? TelemetrySnapshot()
        guard
            telemetry.hasVisibleRideValues || identity?.protocol == .vesc || identity?.protocol == .backfire
                || identity?.protocol == .catalog
        else { return nil }
        let recording = displayState.logicalRide
        let statistics = recording.flatMap {
            (ride) -> MobileRideMapLiveActivityStatisticsDto? in
            guard let connectedPlatformIdentifier,
                recordingMatchesConnectedVehicle(
                    associatedVehicle: ride.associatedVehicle,
                    connectedPlatformId: connectedPlatformIdentifier
                )
            else { return nil }
            return ride.liveActivityStatistics
        }
        let routeDistance =
            (recording?.summary.pointCount ?? 0) > 0
            ? statistics.map { Distance(value: $0.distanceMillimetres) } : nil
        let isNonVescBoard = identity?.protocol == .backfire || identity?.protocol == .catalog
        let isBalancePackage =
            identity?.vescApplication == .refloat || identity?.vescApplication == .float
        let boardDistances = isNonVescBoard || isBalancePackage
        let application: VescApplication =
            isNonVescBoard ? .absent : (identity?.vescApplication ?? .pending)
        let tripDistance: Distance? =
            switch identity?.protocol {
            case .backfire:
                telemetry.tripDistance
            case .catalog:
                telemetry.tripDistance ?? routeDistance
            case .vesc where isBalancePackage:
                telemetry.tripDistance ?? routeDistance
            case .vesc, .veteranLeaperkimNosfet, .begodeGotway, nil:
                routeDistance
            }
        self.init(
            title: title ?? Self.defaultTitle,
            vehicleKind: identity?.vehicleKind ?? .unknown,
            application: application,
            controllerState: .unknown,
            operatingState: telemetry.operatingState,
            operatingMode: telemetry.vescOperatingMode ?? .unknown,
            warning: telemetry.vescWarning ?? .unknown,
            stopReason: telemetry.vescStopReason ?? .none,
            boardSpeed: telemetry.speed,
            speedObservedAt: telemetry.speedObservedAt,
            tripDistance: tripDistance,
            odometer: boardDistances ? telemetry.distance : nil,
            rideDuration: statistics.map { MonotonicMilliseconds($0.durationMilliseconds) },
            dutyCycle: telemetry.pwm,
            dutyHeadroom: telemetry.dutyHeadroom,
            dutyHeadroomApplicability: telemetry.pwmHeadroomApplicability,
            batteryVoltage: telemetry.voltage,
            batteryLevelReported: telemetry.batteryLevelReported,
            batteryLevelEstimated: telemetry.batteryLevelEstimated,
            batteryCurrent: telemetry.batteryCurrent,
            powerFlow: telemetry.powerFlow,
            motorCurrent: telemetry.motorCurrent,
            boardAngle: telemetry.pitch,
            balanceAngle: telemetry.balanceAngle,
            roll: telemetry.roll,
            controllerTemperature: telemetry.controllerTemperature,
            motorTemperature: telemetry.motorTemperature,
            footpad: telemetry.footpad,
            lastUpdate: telemetry.at ?? displayState.lastUpdate,
            isVescProtocol: identity?.protocol != .backfire && identity?.protocol != .catalog
        )
    }

    public var batteryVoltageMetricValue: PevDashboardMetricValue {
        vescMetricValue(batteryVoltage) {
            RideUnits.voltageText(millivolts: $0.value)
        }
    }

    public var motorCurrentMetricValue: PevDashboardMetricValue {
        vescMetricValue(motorCurrent) {
            RideUnits.currentText(milliamps: $0.value)
        }
    }

    public var batteryCurrentMetricValue: PevDashboardMetricValue {
        vescMetricValue(batteryCurrent) {
            $0.displayText
        }
    }

    public var boardAngleMetricValue: PevDashboardMetricValue {
        vescMetricValue(boardAngle) {
            RideUnits.angleText(millidegrees: $0.value)
        }
    }

    public var controllerTemperatureMetricValue: PevDashboardMetricValue {
        vescMetricValue(controllerTemperature) {
            RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 1)
        }
    }

    public var dutyCycleMetricValue: PevDashboardMetricValue {
        vescMetricValue(dutyCycle) {
            RideUnits.percentText(abs(Int($0.permille)) / 10)
        }
    }

    public var dutyHeadroomMetricValue: PevDashboardMetricValue {
        switch dutyHeadroomApplicability {
        case .available:
            guard let dutyHeadroom else {
                return .unavailable
            }

            let value = RideUnits.percentText(dutyHeadroom.value)
            return .available(display: value, accessibility: value)
        case .notApplicable:
            let value = pevLocalizedText("metric.availability.not_applicable")
            return .status(display: value, accessibility: value)
        case .unavailable:
            return .unavailable
        }
    }

    public var dutyHeadroomProgress: Double? {
        dutyHeadroom.map { Double($0.value) / 100.0 }
    }

    public var dutyHeadroomProgressMetricValue: PevDashboardMetricValue {
        switch dutyHeadroomMetricValue {
        case .available(let display, let accessibility):
            .available(display: display + "%", accessibility: accessibility + "%")
        case .status, .unavailable:
            dutyHeadroomMetricValue
        }
    }

    public var balanceAngleMetricValue: PevDashboardMetricValue {
        vescMetricValue(balanceAngle) {
            RideUnits.angleText(millidegrees: $0.value)
        }
    }

    public var motorTemperatureMetricValue: PevDashboardMetricValue {
        vescMetricValue(motorTemperature) {
            RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 1)
        }
    }

    public var footpadMetricValue: PevDashboardMetricValue {
        vescMetricValue(footpad, text: \.stateDisplayText)
    }

    public var batteryDetail: VescBatteryDetail {
        if let batteryLevelReported {
            return .reported(level: batteryLevelReported, current: batteryCurrent)
        }
        if let batteryLevelEstimated {
            return .estimated(level: batteryLevelEstimated, current: batteryCurrent)
        }
        return .unavailable(current: batteryCurrent)
    }

    public var batteryReadback: VescBatteryReadback {
        switch batteryDetail {
        case .reported(let level, let current):
            .reported(
                level: RideUnits.percentText(level.value),
                current: current.map(\.displayText)
            )
        case .estimated(let level, let current):
            .estimated(
                level: RideUnits.percentText(level.value),
                current: current.map(\.displayText)
            )
        case .unavailable(let current):
            .unavailable(current: current.map(\.displayText))
        }
    }

    public var motorCurrentDetail: VescMotorCurrentDetail {
        motorCurrent == nil ? .unavailable : .available(powerFlow: powerFlow)
    }

    public var boardAngleDetail: VescBoardAngleDetail {
        guard let boardAngle else { return .unavailable }
        let orientation: VescBoardOrientation
        if boardAngle.value < 0 {
            orientation = .noseDown
        } else if boardAngle.value > 0 {
            orientation = .noseUp
        } else {
            orientation = .level
        }
        return .available(orientation: orientation, balanceAngle: balanceAngle)
    }

    public var boardAngleReadback: VescBoardAngleReadback {
        switch boardAngleDetail {
        case .available(let orientation, let balanceAngle):
            .available(
                orientation: orientation,
                balanceAngle: balanceAngle.map { RideUnits.angleText(millidegrees: $0.value) }
            )
        case .unavailable:
            .unavailable
        }
    }

    public var controllerTemperatureDetail: VescControllerTemperatureDetail {
        motorTemperature.map(VescControllerTemperatureDetail.available) ?? .unavailable
    }

    public var controllerTemperatureReadback: VescControllerTemperatureReadback {
        switch controllerTemperatureDetail {
        case .available(let motorTemperature):
            .available(
                motorTemperature: RideUnits.temperatureText(
                    millicelsius: motorTemperature.value,
                    fractionDigits: 1
                )
            )
        case .unavailable:
            .unavailable
        }
    }
}

private func vescMetricValue<Value>(
    _ value: Value?,
    text: (Value) -> String
) -> PevDashboardMetricValue {
    guard let value else { return .unavailable }
    let text = text(value)
    return .available(display: text, accessibility: text)
}

extension VescRideSnapshot {
    public static func dashboardSupport(
        for snapshot: VescRideSnapshot?,
        phase: SessionConnectionPhase,
        at now: MonotonicMilliseconds,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> VescRideDashboardSupport {
        if let staleElapsed = snapshot?.staleTelemetryElapsed(at: now, staleAfter: staleThreshold) {
            return .telemetryStale(elapsed: staleElapsed)
        }
        if let snapshot,
            case .available(let display, let accessibility) = snapshot.dutyHeadroomProgressMetricValue,
            let progress = snapshot.dutyHeadroomProgress
        {
            return .dutyHeadroom(
                metricValue: .available(display: display, accessibility: accessibility),
                progress: progress
            )
        }
        if snapshot == nil, phase == .live {
            return .telemetryPending
        }
        return .none
    }

    public func updateAge(
        at now: MonotonicMilliseconds,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> EucRideUpdateAge {
        rideUpdateAge(updatedAt: lastUpdate, at: now, staleAfter: staleThreshold)
    }

    public func staleTelemetryElapsed(
        at now: MonotonicMilliseconds,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> MonotonicMilliseconds? {
        let age = updateAge(at: now, staleAfter: staleThreshold)
        guard age.freshness == .stale else { return nil }
        return age.elapsed
    }
}

public enum RideHeroSeverity: Equatable, Hashable, Sendable {
    case nominal
    case caution
    case critical
    case unavailable
}

public enum RideHeroReadout: Equatable, Hashable, Sendable {
    case available(
        value: String,
        unit: String,
        freshness: EucRideUpdateFreshness,
        severity: RideHeroSeverity
    )
    case unavailable(
        freshness: EucRideUpdateFreshness,
        severity: RideHeroSeverity
    )

    public var displayValue: String? {
        guard case .available(let value, _, _, _) = self else { return nil }
        return value
    }

    public var displayUnit: String? {
        guard case .available(_, let unit, _, _) = self else { return nil }
        return unit
    }

    public var isAvailable: Bool {
        if case .available = self { true } else { false }
    }

    public var isStale: Bool {
        switch self {
        case .available(_, _, .stale, _), .unavailable(.stale, _):
            true
        case .available(_, _, .fresh, _), .available(_, _, .unavailable, _),
            .unavailable(.fresh, _), .unavailable(.unavailable, _):
            false
        }
    }

    public static func euc(
        state: EucRideScreenState?,
        now: MonotonicMilliseconds,
        useMetricUnits: Bool = false
    ) -> Self {
        let baseFreshness =
            state?.updateAge(
                at: now,
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).freshness ?? .unavailable
        let speedFreshness: EucRideUpdateFreshness =
            if baseFreshness == .fresh, let speedAt = state?.telemetry?.speedObservedAt {
                RideDisplayPolicy.telemetryIsFresh(observedAt: speedAt, now: now)
                    ? .fresh : .stale
            } else {
                baseFreshness
            }
        let severity = rideHeroSeverity(
            state?.warningState(
                at: now,
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).severity ?? .unavailable
        )
        guard let state, let speed = state.telemetry?.speed else {
            return .unavailable(freshness: speedFreshness, severity: severity)
        }
        return .available(
            value: RideUnits.speedText(
                millimetersPerSecond: Int64(speed.value),
                useMetricUnits: useMetricUnits
            ),
            unit: RideUnits.speedUnit(useMetricUnits: useMetricUnits),
            freshness: speedFreshness,
            severity: severity
        )
    }

    public static func vesc(
        snapshot: VescRideSnapshot?,
        now: MonotonicMilliseconds,
        useMetricUnits: Bool = false
    ) -> Self {
        let baseFreshness =
            snapshot?.updateAge(
                at: now,
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).freshness ?? .unavailable
        let speedFreshness: EucRideUpdateFreshness =
            if baseFreshness == .fresh {
                if let speedAt = snapshot?.speedObservedAt {
                    RideDisplayPolicy.telemetryIsFresh(observedAt: speedAt, now: now)
                        ? .fresh : .stale
                } else {
                    .unavailable
                }
            } else {
                baseFreshness
            }
        let severity = rideHeroSeverity(snapshot?.warning ?? .unknown)
        guard let boardSpeed = snapshot?.boardSpeed, speedFreshness != .unavailable else {
            return .unavailable(freshness: speedFreshness, severity: severity)
        }
        let displayedSpeed =
            (snapshot?.application == .refloat || snapshot?.application == .float)
            ? Int32(clamping: boardSpeed.value.magnitude)
            : boardSpeed.value
        return .available(
            value: RideUnits.speedText(
                millimetersPerSecond: Int64(displayedSpeed),
                useMetricUnits: useMetricUnits
            ),
            unit: RideUnits.speedUnit(useMetricUnits: useMetricUnits),
            freshness: speedFreshness,
            severity: severity
        )
    }
}

private func rideHeroSeverity(_ severity: EucRideWarningSeverity) -> RideHeroSeverity {
    switch severity {
    case .normal: .nominal
    case .caution, .reduceAcceleration: .caution
    case .limpHome, .failed: .critical
    case .unavailable: .unavailable
    }
}

private func rideHeroSeverity(_ warning: VescRideWarning) -> RideHeroSeverity {
    switch warning {
    case .none: .nominal
    case .lowVoltage, .highVoltage, .mosfetTemperature, .motorTemperature,
        .current, .dutyPushback, .speedPushback, .temperaturePushback, .wheelslip, .sensors,
        .lowBattery:
        .caution
    case .error, .bmsConnection: .critical
    case .unknown: .unavailable
    }
}

extension TelemetrySnapshot {
    fileprivate var pwmHeadroomValue: RiderHeadroomValue {
        for case .pwmHeadroom(let value) in riderDashboardProjection.safetyMetrics {
            return value
        }
        return .unavailable
    }

    fileprivate var pwmHeadroomApplicability: EucRideMetricApplicability {
        switch pwmHeadroomValue {
        case .available: .available
        case .notApplicable: .notApplicable
        case .unavailable: .unavailable
        }
    }

    fileprivate var dutyHeadroom: BatteryLevel? {
        guard case .available(let permille) = pwmHeadroomValue else { return nil }
        return BatteryLevel(value: UInt8(permille / 10))
    }
}

public enum ReadbackAvailability: Equatable, Hashable, Sendable {
    case available
    case unavailable
    case unsupported

    fileprivate init(_ dto: MobileReadbackAvailabilityDto) {
        switch dto {
        case .available:
            self = .available
        case .unavailable:
            self = .unavailable
        case .unsupported:
            self = .unsupported
        }
    }
}

public struct ReadbackValue<Value: Equatable & Hashable & Sendable>: Equatable, Hashable, Sendable {
    public let value: Value?
    public let availability: ReadbackAvailability

    private init(value: Value?, availability: ReadbackAvailability) {
        self.value = value
        self.availability = availability
    }

    public static func available(_ value: Value) -> Self {
        Self(value: value, availability: .available)
    }

    public static var unavailable: Self {
        Self(value: nil, availability: .unavailable)
    }

    public static var unsupported: Self {
        Self(value: nil, availability: .unsupported)
    }
}

public struct PedalMode: Equatable, Hashable, Sendable {
    public enum Kind: Equatable, Hashable, Sendable {
        case hard
        case medium
        case soft

        public var displayName: String {
            switch self {
            case .hard:
                "Hard"
            case .medium:
                "Medium"
            case .soft:
                "Soft"
            }
        }
    }

    public enum Value: Equatable, Hashable, Sendable {
        case hardnessPercent(UInt8)
        case documented(Kind)
        case rawMode(UInt16)
    }

    public let value: Value

    public var percent: UInt8? {
        guard case .hardnessPercent(let percent) = value else {
            return nil
        }
        return percent
    }

    public var rawMode: UInt16? {
        guard case .rawMode(let rawMode) = value else {
            return nil
        }
        return rawMode
    }

    public var documentedKind: Kind? {
        guard case .documented(let kind) = value else {
            return nil
        }
        return kind
    }

    public init(hardnessPercent: UInt8) {
        self.value = .hardnessPercent(hardnessPercent)
    }

    public static func documented(_ kind: Kind) -> Self {
        Self(value: .documented(kind))
    }

    public static func rawMode(_ value: UInt16) -> Self {
        Self(value: .rawMode(value))
    }

    private init(value: Value) {
        self.value = value
    }
}

public struct RollAngle: Equatable, Hashable, Sendable {
    public enum Kind: Equatable, Hashable, Sendable {
        case low
        case medium
        case high

        public var displayName: String {
            switch self {
            case .low:
                "Low"
            case .medium:
                "Medium"
            case .high:
                "High"
            }
        }
    }

    public enum Value: Equatable, Hashable, Sendable {
        case documented(Kind)
        case rawAngle(UInt16)
    }

    public let value: Value

    public var rawAngle: UInt16? {
        guard case .rawAngle(let rawAngle) = value else {
            return nil
        }
        return rawAngle
    }

    public var documentedKind: Kind? {
        guard case .documented(let kind) = value else {
            return nil
        }
        return kind
    }

    public static func documented(_ kind: Kind) -> Self {
        Self(value: .documented(kind))
    }

    public static func rawAngle(_ value: UInt16) -> Self {
        Self(value: .rawAngle(value))
    }

    private init(value: Value) {
        self.value = value
    }
}

public struct SpeedAlarmMode: Equatable, Hashable, Sendable {
    public enum Kind: Equatable, Hashable, Sendable {
        case both
        case stageOneOnly
        case off
        case pwmTiltback

        public var displayName: String {
            switch self {
            case .both:
                "Both alarms"
            case .stageOneOnly:
                "Stage 1 only"
            case .off:
                "Off"
            case .pwmTiltback:
                "PWM tiltback"
            }
        }
    }

    public enum Value: Equatable, Hashable, Sendable {
        case documented(Kind)
        case rawMode(UInt16)
    }

    public let value: Value

    public var rawMode: UInt16? {
        guard case .rawMode(let rawMode) = value else { return nil }
        return rawMode
    }

    public var documentedKind: Kind? {
        guard case .documented(let kind) = value else { return nil }
        return kind
    }

    public static func documented(_ kind: Kind) -> Self {
        Self(value: .documented(kind))
    }

    public static func rawMode(_ value: UInt16) -> Self {
        Self(value: .rawMode(value))
    }

    private init(value: Value) {
        self.value = value
    }
}

public struct SpeedReadout: Equatable, Hashable, Sendable {
    public let millimetersPerSecond: Int32?
    public let source: ReadbackSource?
    public let quality: ReadbackQuality?

    public init(snapshot: TelemetrySnapshot?) {
        self.init(
            millimetersPerSecond: snapshot?.speed?.value,
            source: snapshot?.speedSource,
            quality: snapshot?.speedQuality
        )
    }

    public init(
        millimetersPerSecond: Int32?,
        source: ReadbackSource? = nil,
        quality: ReadbackQuality? = nil
    ) {
        self.millimetersPerSecond = millimetersPerSecond
        self.source = source
        self.quality = quality
    }

    public var displayValue: String {
        guard let millimetersPerSecond else {
            return "--"
        }
        return RideUnits.speedText(millimetersPerSecond: millimetersPerSecond)
    }

    public var displayUnit: String {
        RideUnits.speedUnit
    }
}

public typealias PhoneLocationFreshness = EucRideUpdateFreshness

public struct PhoneLocationReadback: Equatable, Hashable, Sendable {
    public let speed: SpeedReadout
    public let receivedAt: MonotonicMilliseconds?

    public init(
        snapshot: MobilePhoneLocationSnapshotDto,
        receivedAt: MonotonicMilliseconds? = nil
    ) {
        self.speed = SpeedReadout(millimetersPerSecond: snapshot.gpsSpeed?.value.value)
        self.receivedAt =
            speed.millimetersPerSecond == nil || snapshot.latestSample == nil
            ? nil
            : receivedAt
    }

    public func freshness(
        at now: MonotonicMilliseconds,
        staleAfter: MonotonicMilliseconds = RideTelemetryFreshnessPolicy.staleAfter
    ) -> PhoneLocationFreshness {
        rideUpdateAge(updatedAt: receivedAt, at: now, staleAfter: staleAfter).freshness
    }

    public func detail(at now: MonotonicMilliseconds) -> String {
        switch freshness(at: now) {
        case .unavailable:
            pevLocalizedText("gps.detail.unavailable")
        case .fresh:
            pevLocalizedText("gps.detail.fresh")
        case .stale:
            pevLocalizedText("gps.detail.stale")
        }
    }

    public var speedMetricValue: PevDashboardMetricValue {
        guard let speed = speed.millimetersPerSecond else { return .unavailable }
        let text = RideUnits.speedText(millimetersPerSecond: speed)
        return .available(display: text, accessibility: text)
    }

    public var speedUnit: String {
        guard speed.millimetersPerSecond != nil else { return "" }
        return RideUnits.speedUnit
    }
}

public enum BmsTopologyConfidence: Equatable, Hashable, Sendable {
    case verified
    case inferred
    case unverified

    fileprivate init(_ dto: MobileBmsTopologyConfidenceDto) {
        switch dto {
        case .verified:
            self = .verified
        case .inferred:
            self = .inferred
        case .unverified:
            self = .unverified
        }
    }
}

public enum BmsAlertLevel: Equatable, Hashable, Sendable {
    case nominal
    case warning
    case critical
    case unknown

    fileprivate init(_ dto: MobileBmsAlertLevelDto) {
        switch dto {
        case .nominal:
            self = .nominal
        case .warning:
            self = .warning
        case .critical:
            self = .critical
        case .unknown:
            self = .unknown
        }
    }
}

public struct BmsTopology: Equatable, Hashable, Sendable {
    public let layoutLabel: String
    public let seriesGroupCount: Int?
    public let parallelCount: Int?
    public let packCount: Int
    public let bmsCount: Int
    public let confidence: BmsTopologyConfidence

    public init(
        layoutLabel: String,
        seriesGroupCount: Int?,
        parallelCount: Int?,
        packCount: Int,
        bmsCount: Int,
        confidence: BmsTopologyConfidence
    ) {
        self.layoutLabel = layoutLabel
        self.seriesGroupCount = seriesGroupCount
        self.parallelCount = parallelCount
        self.packCount = packCount
        self.bmsCount = bmsCount
        self.confidence = confidence
    }

    fileprivate init(_ dto: MobileBmsTopologyDto) {
        self.init(
            layoutLabel: dto.layoutLabel,
            seriesGroupCount: dto.seriesGroupCount.map(Int.init),
            parallelCount: dto.parallelCount.map(Int.init),
            packCount: Int(dto.packCount),
            bmsCount: Int(dto.bmsCount),
            confidence: BmsTopologyConfidence(dto.confidence)
        )
    }
}

public struct BmsGroupSnapshot: Equatable, Hashable, Sendable, Identifiable {
    public var id: Int { index }

    public let index: Int
    public let packNumber: Int?
    public let packReadingIndex: Int?
    public let label: String?
    public let voltage: Voltage?
    public let latestVoltage: Voltage?
    public let recentVoltages: [Voltage]
    public let recentObservationMilliseconds: [UInt64]
    public let temperature: Temperature?
    public let resistance: Resistance?
    public let isBalancing: Bool?
    public let alertLevel: BmsAlertLevel
    public let detail: String?

    public init(
        index: Int,
        packNumber: Int? = nil,
        packReadingIndex: Int? = nil,
        label: String? = nil,
        voltage: Voltage? = nil,
        latestVoltage: Voltage? = nil,
        recentVoltages: [Voltage] = [],
        recentObservationMilliseconds: [UInt64] = [],
        temperature: Temperature? = nil,
        resistance: Resistance? = nil,
        isBalancing: Bool? = nil,
        alertLevel: BmsAlertLevel = .nominal,
        detail: String? = nil
    ) {
        self.index = index
        self.packNumber = packNumber
        self.packReadingIndex = packReadingIndex
        self.label = label
        self.voltage = voltage
        self.latestVoltage = latestVoltage ?? voltage
        self.recentVoltages = recentVoltages.isEmpty ? voltage.map { [$0] } ?? [] : recentVoltages
        self.recentObservationMilliseconds = recentObservationMilliseconds
        self.temperature = temperature
        self.resistance = resistance
        self.isBalancing = isBalancing
        self.alertLevel = alertLevel
        self.detail = detail
    }

    fileprivate init(_ dto: MobileBmsGroupSnapshotDto) {
        self.init(
            index: Int(dto.index),
            packNumber: dto.packNumber.map(Int.init),
            packReadingIndex: dto.packReadingIndex.map(Int.init),
            label: dto.label,
            voltage: dto.voltage?.value,
            latestVoltage: dto.latestVoltage,
            recentVoltages: dto.recentVoltages,
            recentObservationMilliseconds: dto.recentObservationMilliseconds,
            temperature: dto.temperature?.value,
            resistance: dto.resistance,
            isBalancing: dto.isBalancing,
            alertLevel: BmsAlertLevel(dto.alertLevel),
            detail: dto.detail
        )
    }
}

extension BmsGroupSnapshot {
    public var voltageMetricValue: PevDashboardMetricValue {
        bmsVoltageMetricValue(voltage)
    }

    public var temperatureMetricValue: PevDashboardMetricValue {
        bmsTemperatureMetricValue(temperature)
    }

    public var resistanceMetricValue: PevDashboardMetricValue {
        guard let resistance else { return .unavailable }
        let text = RideUnits.decimalString(Double(resistance.value), fractionDigits: 0)
        return .available(display: text, accessibility: text)
    }
}

public struct BmsFault: Equatable, Hashable, Sendable, Identifiable {
    public var id: String { code }

    public let code: String
    public let label: String
    public let level: BmsAlertLevel

    public init(code: String, label: String, level: BmsAlertLevel) {
        self.code = code
        self.label = label
        self.level = level
    }

    fileprivate init(_ dto: MobileBmsFaultDto) {
        self.init(code: dto.code, label: dto.label, level: BmsAlertLevel(dto.alertLevel))
    }
}

public struct BmsEnergyHeroPresentation: Equatable, Hashable, Sendable {
    public let metricValue: PevDashboardMetricValue
    public let unit: String
    public let accessibilityUnit: String
    public let detail: String
    public let progress: Double
}

public struct BmsOverviewPresentation: Equatable, Hashable, Sendable {
    public let averageGroupVoltage: Voltage?
    public let lowestGroupVoltage: Voltage?
    public let lowestGroupLabel: String
    public let highestTemperature: Temperature?
    public let highestTemperatureLabel: String
    public let energyHero: BmsEnergyHeroPresentation?
    public let shouldShowBalancingSummary: Bool
    public let shouldShowFaultSummary: Bool

    public var averageGroupMetricValue: PevDashboardMetricValue? {
        averageGroupVoltage.map(bmsVoltageMetricValue)
    }

    public var lowestGroupMetricValue: PevDashboardMetricValue? {
        lowestGroupVoltage.map(bmsVoltageMetricValue)
    }

    public var highestTemperatureMetricValue: PevDashboardMetricValue? {
        highestTemperature.map(bmsTemperatureMetricValue)
    }
}

public struct BmsUnknownTopologyCapturePresentation: Equatable, Hashable, Sendable {
    public let title: String
    public let detail: String
    public let state: String
}

public struct BmsSnapshot: Equatable, Hashable, Sendable {
    /// Core-owned observation count and highest identity, independent of physical topology.
    public let observedGroupCount: Int?
    public let highestGroupIndex: Int?
    public let availability: ReadbackAvailability
    public let topology: BmsTopology
    public let pageSelector: UInt8?
    public let pageTag: UInt16?
    public let pageKind: String?
    public let pageVerification: VerificationState?
    public let energyPercent: BatteryLevel?
    public let energyPercentSource: ReadbackSource?
    public let voltage: Voltage?
    public let current: BatteryCurrent?
    public let bmsPackCurrent0: BatteryCurrent?
    public let bmsPackCurrent1: BatteryCurrent?
    public let cellDelta: VoltageDelta?
    public let lowestGroupIndex: Int?
    public let highestTemperature: Temperature?
    public let temperatureReadings: [Temperature]
    public let highestTemperatureLabel: String?
    public let balancingSummary: String?
    public let balancingDetail: String?
    public let faultSummary: String?
    public let faultDetail: String?
    public let groups: [BmsGroupSnapshot]
    /// Newly decoded raw readings kept separate from the displayed cross-page summary.
    public let rawObservations: [BmsRawVoltageObservation]
    public let faults: [BmsFault]
    public let captureActionTitle: String?
    public let captureActionState: String?

    public init(
        availability: ReadbackAvailability = .available,
        topology: BmsTopology,
        pageSelector: UInt8? = nil,
        pageTag: UInt16? = nil,
        pageKind: String? = nil,
        pageVerification: VerificationState? = nil,
        energyPercent: BatteryLevel? = nil,
        energyPercentSource: ReadbackSource? = nil,
        voltage: Voltage? = nil,
        current: BatteryCurrent? = nil,
        bmsPackCurrent0: BatteryCurrent? = nil,
        bmsPackCurrent1: BatteryCurrent? = nil,
        cellDelta: VoltageDelta? = nil,
        lowestGroupIndex: Int? = nil,
        observedGroupCount: Int? = nil,
        highestGroupIndex: Int? = nil,
        highestTemperature: Temperature? = nil,
        temperatureReadings: [Temperature] = [],
        highestTemperatureLabel: String? = nil,
        balancingSummary: String? = nil,
        balancingDetail: String? = nil,
        faultSummary: String? = nil,
        faultDetail: String? = nil,
        groups: [BmsGroupSnapshot] = [],
        rawObservations: [BmsRawVoltageObservation] = [],
        faults: [BmsFault] = [],
        captureActionTitle: String? = nil,
        captureActionState: String? = nil
    ) {
        let hasReadbackData = availability == .available
        self.availability = availability
        self.topology = topology
        self.pageSelector = hasReadbackData ? pageSelector : nil
        self.pageTag = hasReadbackData ? pageTag : nil
        self.pageKind = hasReadbackData ? pageKind : nil
        self.pageVerification = hasReadbackData ? pageVerification : nil
        self.energyPercent = hasReadbackData ? energyPercent : nil
        self.energyPercentSource = hasReadbackData && energyPercent != nil ? energyPercentSource : nil
        self.voltage = hasReadbackData ? voltage : nil
        self.current = hasReadbackData ? current : nil
        self.bmsPackCurrent0 = hasReadbackData ? bmsPackCurrent0 : nil
        self.bmsPackCurrent1 = hasReadbackData ? bmsPackCurrent1 : nil
        self.cellDelta = hasReadbackData ? cellDelta : nil
        self.lowestGroupIndex = hasReadbackData ? lowestGroupIndex : nil
        self.observedGroupCount = hasReadbackData ? observedGroupCount : nil
        self.highestGroupIndex = hasReadbackData ? highestGroupIndex : nil
        self.highestTemperature = hasReadbackData ? highestTemperature : nil
        self.temperatureReadings = hasReadbackData ? temperatureReadings : []
        self.highestTemperatureLabel = hasReadbackData ? highestTemperatureLabel : nil
        self.balancingSummary = hasReadbackData ? balancingSummary : nil
        self.balancingDetail = hasReadbackData ? balancingDetail : nil
        self.faultSummary = hasReadbackData ? faultSummary : nil
        self.faultDetail = hasReadbackData ? faultDetail : nil
        self.groups = hasReadbackData ? groups : []
        self.rawObservations = hasReadbackData ? rawObservations : []
        self.faults = hasReadbackData ? faults : []
        self.captureActionTitle = hasReadbackData ? captureActionTitle : nil
        self.captureActionState = hasReadbackData ? captureActionState : nil
    }

    public init(_ dto: MobileBmsSnapshotDto) {
        self.init(
            availability: ReadbackAvailability(dto.availability),
            topology: BmsTopology(dto.topology),
            pageSelector: dto.pageSelector,
            pageTag: dto.pageTag,
            pageKind: dto.pageKind,
            pageVerification: dto.pageVerification.map(VerificationState.init),
            energyPercent: dto.energyPercent?.value,
            energyPercentSource: dto.energyPercent.map { ReadbackSource($0.source) },
            voltage: dto.voltage?.value,
            current: dto.current?.value,
            bmsPackCurrent0: dto.bmsPackCurrent0?.value,
            bmsPackCurrent1: dto.bmsPackCurrent1?.value,
            cellDelta: dto.cellDelta?.value,
            lowestGroupIndex: dto.lowestGroupIndex.map(Int.init),
            observedGroupCount: Int(dto.observedGroupCount),
            highestGroupIndex: dto.highestGroupIndex.map(Int.init),
            highestTemperature: dto.highestTemperature?.value,
            temperatureReadings: dto.temperatures.map(\.value),
            highestTemperatureLabel: dto.highestTemperatureLabel,
            balancingSummary: dto.balancingSummary,
            balancingDetail: dto.balancingDetail,
            faultSummary: dto.faultSummary,
            faultDetail: dto.faultDetail,
            groups: dto.groups.map(BmsGroupSnapshot.init),
            rawObservations: dto.rawObservations.map(BmsRawVoltageObservation.init),
            faults: dto.faults.map(BmsFault.init),
            captureActionTitle: dto.captureActionTitle,
            captureActionState: dto.captureActionState
        )
    }

    public var shouldRenderReadback: Bool {
        availability != .available
            || energyPercent != nil
            || pageSelector != nil
            || pageTag != nil
            || pageKind != nil
            || voltage != nil
            || current != nil
            || bmsPackCurrent0 != nil
            || bmsPackCurrent1 != nil
            || !temperatureReadings.isEmpty
            || highestTemperature != nil
    }

    public var energyProgress: Double? {
        energyPercent.map { min(max(Double($0.value) / 100, 0), 1) }
    }

    public var energyMetricValue: PevDashboardMetricValue {
        bmsMetricValue(energyPercent) {
            RideUnits.percentText($0.value) + "%"
        }
    }

    public var captureActionMetricValue: PevDashboardMetricValue {
        bmsMetricValue(captureActionTitle) { $0 }
    }

    public var voltageMetricValue: PevDashboardMetricValue {
        bmsMetricValue(voltage, accessibilityUnit: RideUnits.voltageUnit) {
            RideUnits.voltageText(millivolts: $0.value)
        }
    }

    public var readbackRows: [SessionDebugRow] {
        var rows = [
            SessionDebugRow(
                id: "availability",
                label: "availability",
                metricValue: .status(
                    display: availability.displayText,
                    accessibility: availability.displayText
                )
            ),
            SessionDebugRow(
                id: "page",
                label: "page",
                metricValue: bmsPageMetricValue(
                    selector: pageSelector,
                    tag: pageTag,
                    kind: pageKind
                ),
                role: .transportMetadata
            ),
            SessionDebugRow(
                id: "page-verification",
                label: "page verification",
                metricValue: pageVerification.map { verification in
                    .status(
                        display: verification.displayText,
                        accessibility: verification.displayText
                    )
                } ?? .unavailable,
                role: .transportMetadata
            ),
            SessionDebugRow(
                id: "charge",
                label: "charge",
                metricValue: energyMetricValue
            ),
            SessionDebugRow(
                id: "voltage",
                label: "voltage",
                metricValue: voltageMetricValue
            ),
            SessionDebugRow(
                id: "current",
                label: "current",
                metricValue: bmsMetricValue(current) {
                    $0.displayText
                }
            ),
        ]
        if let bmsPackCurrent0 {
            rows.append(
                SessionDebugRow(
                    id: "bms-current-0",
                    label: "bms current 0",
                    metricValue: bmsMetricValue(bmsPackCurrent0) {
                        $0.displayText
                    }
                )
            )
        }
        if let bmsPackCurrent1 {
            rows.append(
                SessionDebugRow(
                    id: "bms-current-1",
                    label: "bms current 1",
                    metricValue: bmsMetricValue(bmsPackCurrent1) {
                        $0.displayText
                    }
                )
            )
        }
        rows += [
            SessionDebugRow(
                id: "high-group",
                label: "high group",
                metricValue: bmsMetricValue(highGroupVoltage, accessibilityUnit: RideUnits.voltageUnit) {
                    RideUnits.voltageText(millivolts: $0.value, fractionDigits: 3)
                }
            ),
            SessionDebugRow(
                id: "low-group",
                label: "low group",
                metricValue: bmsMetricValue(lowGroupVoltage, accessibilityUnit: RideUnits.voltageUnit) {
                    RideUnits.voltageText(millivolts: $0.value, fractionDigits: 3)
                }
            ),
            SessionDebugRow(
                id: "delta",
                label: "delta",
                metricValue: bmsMetricValue(cellDelta, accessibilityUnit: "mV") { String($0.value) }
            ),
            SessionDebugRow(
                id: "lowest-group",
                label: "lowest group",
                metricValue: bmsMetricValue(lowestGroupIndex, format: String.init)
            ),
            SessionDebugRow(
                id: "temperature",
                label: "temperature",
                metricValue: bmsMetricValue(highestTemperature, accessibilityUnit: RideUnits.temperatureUnit) {
                    RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 1)
                }
            ),
            SessionDebugRow(
                id: "temperature-sensors",
                label: "temperature sensors",
                metricValue: temperatureReadings.isEmpty
                    ? .unavailable
                    : bmsMetricValue(temperatureReadings.count, format: String.init)
            ),
            SessionDebugRow(
                id: "topology",
                label: "topology",
                metricValue: .status(
                    display: topologyDisplayLabel,
                    accessibility: topologyDisplayLabel
                )
            ),
        ]
        return rows
    }

    public var averageGroupVoltage: Voltage? {
        guard !groupVoltages.isEmpty else {
            return nil
        }

        let total = groupVoltages.reduce(0) { partial, voltage in
            partial + Int64(voltage.value)
        }
        let count = Int64(groupVoltages.count)
        return Voltage(value: Int32(total / count))
    }

    public var lowestGroupLabel: String? {
        lowestGroupIndex.map { pevLocalizedText("bms.cell_map.group_label", Int64($0)) }
    }

    /// User-facing description derived from the readings currently retained by the cell map.
    ///
    /// An unverified decoder layout must not turn the count of reported cell groups into a
    /// physical series, parallel, bank, or pack claim.
    public var topologyDisplayLabel: String {
        guard
            topology.confidence == .unverified,
            topology.seriesGroupCount == nil,
            topology.parallelCount == nil,
            !groups.isEmpty
        else {
            return topology.layoutLabel
        }
        return pevLocalizedText("bms.topology.reported_groups_unverified", Int64(observedGroupCount ?? groups.count))
    }

    public var overviewPresentation: BmsOverviewPresentation {
        let hasCellVoltageEvidence = groups.contains { group in
            group.voltage.map { $0.value > 0 } ?? false
        }
        let averageGroupVoltage =
            hasCellVoltageEvidence
            ? self.averageGroupVoltage.flatMap { $0.value > 0 ? $0 : nil }
            : nil
        let lowestGroupVoltage =
            lowestGroupIndex
            .flatMap { index in groups.first { $0.index == index }?.voltage }
            .flatMap { $0.value > 0 ? $0 : nil }
        let hasTemperatureEvidence =
            highestTemperature != nil
            && (!temperatureReadings.isEmpty || highestTemperatureLabel != nil)

        return BmsOverviewPresentation(
            averageGroupVoltage: averageGroupVoltage,
            lowestGroupVoltage: lowestGroupVoltage,
            lowestGroupLabel: lowestGroupLabel ?? "",
            highestTemperature: hasTemperatureEvidence ? highestTemperature : nil,
            highestTemperatureLabel: highestTemperatureLabel ?? "",
            energyHero: energyPercent.map { energy in
                let metricText = RideUnits.percentText(energy.value)
                return BmsEnergyHeroPresentation(
                    metricValue: .available(
                        display: metricText,
                        accessibility: metricText + RideUnits.percentUnit
                    ),
                    unit: RideUnits.percentUnit,
                    accessibilityUnit: "",
                    detail: topologyDisplayLabel,
                    progress: min(max(Double(energy.value) / 100, 0), 1)
                )
            },
            shouldShowBalancingSummary: balancingSummary != nil,
            shouldShowFaultSummary: faultSummary != nil
        )
    }

    public var cellMapVisibilitySummary: String {
        pevLocalizedText("bms.cell_map.groups_visible", Int64(groups.count))
    }

    public var cellMapVisibilityMetricValue: PevDashboardMetricValue {
        .available(display: cellMapVisibilitySummary, accessibility: cellMapVisibilitySummary)
    }

    public var cellMapSpreadSummary: String {
        cellDelta.map { pevLocalizedText("bms.cell_map.spread", Int64($0.value)) }
            ?? pevLocalizedText("bms.cell_map.spread_unavailable")
    }

    public var cellMapSpreadMetricValue: PevDashboardMetricValue {
        guard cellDelta != nil else {
            return .status(display: cellMapSpreadSummary, accessibility: cellMapSpreadSummary)
        }
        return .available(display: cellMapSpreadSummary, accessibility: cellMapSpreadSummary)
    }

    public var cellMapFocusSummary: String {
        let flaggedIndices = flaggedGroups.map(\.index)
        guard !flaggedIndices.isEmpty else {
            return lowestGroupLabel.map { pevLocalizedText("bms.cell_map.lowest", $0) } ?? topologyDisplayLabel
        }
        return pevLocalizedText("bms.cell_map.flagged", flaggedIndices.map(String.init).joined(separator: ", "))
    }

    public var cellMapFocusMetricValue: PevDashboardMetricValue {
        .status(display: cellMapFocusSummary, accessibility: cellMapFocusSummary)
    }

    public var cellMapFocusDetail: String? {
        flaggedGroups.lazy.compactMap(\.detail).first ?? highestTemperatureLabel
    }

    public var scrollableCellMapFocusDetail: String {
        cellMapFocusDetail ?? cellMapSpreadSummary
    }

    public func detailGroupStatus(for index: Int) -> String {
        guard let group = groups.first(where: { $0.index == index }) else {
            return topologyDisplayLabel
        }

        if lowestGroupIndex == group.index {
            return cellDelta.map { pevLocalizedText("bms.detail.lowest_below_average", Int64($0.value)) }
                ?? pevLocalizedText("bms.detail.lowest_group")
        }

        guard
            let averageGroupVoltage,
            let groupVoltage = group.voltage
        else {
            return group.label ?? pevLocalizedText("bms.detail.unnamed_group", Int64(group.index))
        }

        let delta = abs(Int(averageGroupVoltage.value) - Int(groupVoltage.value))
        return pevLocalizedText("bms.detail.group_from_average", Int64(group.index), Int64(delta))
    }

    public func detailGroupTrend(for index: Int) -> String {
        groups.first(where: { $0.index == index })?.detail ?? pevLocalizedText("bms.detail.history_unavailable")
    }

    public func detailGroupTrendMetricValue(for index: Int) -> PevDashboardMetricValue {
        let value = pevLocalizedText("bms.detail.trend", detailGroupTrend(for: index))
        return .status(display: value, accessibility: value)
    }

    public func detailGroupTrendDetail(for index: Int) -> String {
        guard groups.contains(where: { $0.index == index }) else {
            return topologyDisplayLabel
        }
        return cellMapSpreadSummary
    }

    public var unknownTopologyVoltageDetail: String {
        topologyDisplayLabel
    }

    public var unknownTopologyVoltageMetricValue: PevDashboardMetricValue {
        bmsVoltageMetricValue(voltage)
    }

    public var balancingMetricValue: PevDashboardMetricValue {
        guard let balancingSummary else { return .unavailable }
        return .status(display: balancingSummary, accessibility: balancingSummary)
    }

    public var balancingMetricDetail: String {
        balancingDetail ?? ""
    }

    public var faultMetricValue: PevDashboardMetricValue {
        guard let faultSummary else { return .unavailable }
        return .status(display: faultSummary, accessibility: faultSummary)
    }

    public var faultMetricDetail: String {
        faultDetail ?? ""
    }

    public var unknownTopologyCellCountMetricValue: PevDashboardMetricValue {
        guard let count = topology.seriesGroupCount else { return .unavailable }
        let value = RideUnits.decimalString(Double(count), fractionDigits: 0)
        return .available(display: value, accessibility: value)
    }

    public var unknownTopologyCellCountDetail: String {
        switch topology.confidence {
        case .verified:
            pevLocalizedText("bms.topology.layout_verified")
        case .inferred:
            pevLocalizedText("bms.topology.layout_inferred")
        case .unverified:
            pevLocalizedText("bms.topology.layout_unverified")
        }
    }

    public var unknownTopologyTemperatureSensorCountMetricValue: PevDashboardMetricValue {
        let sensorCount = groups.compactMap(\.temperature).count
        guard sensorCount > 0 else { return .unavailable }
        let value = RideUnits.decimalString(Double(sensorCount), fractionDigits: 0)
        return .available(display: value, accessibility: value)
    }

    public var unknownTopologyTemperatureDetail: String {
        highestTemperatureLabel ?? pevLocalizedText("bms.topology.sensor_names_unavailable")
    }

    public var unknownTopologySummaryMetricValue: PevDashboardMetricValue {
        guard let faultSummary else { return .unavailable }
        return .status(display: faultSummary, accessibility: faultSummary)
    }

    public var unknownTopologySummaryDetail: String {
        faultDetail ?? ""
    }

    public var unknownTopologyFaultMetricValue: PevDashboardMetricValue {
        guard let fault = faults.first else { return .unavailable }
        return .available(display: fault.code, accessibility: fault.code)
    }

    public var unknownTopologyFaultDetail: String {
        faults.first?.label ?? ""
    }

    public var unknownTopologyCaptureDetail: String {
        faultDetail ?? topologyDisplayLabel
    }

    public var unknownTopologyCapturePresentation: BmsUnknownTopologyCapturePresentation {
        BmsUnknownTopologyCapturePresentation(
            title: captureActionTitle ?? pevLocalizedText("bms.unknown.capture_unavailable"),
            detail: unknownTopologyCaptureDetail,
            state: captureActionState ?? ""
        )
    }

    public var cellMapInteractionHint: String {
        if groups.contains(where: { $0.resistance != nil }) {
            return pevLocalizedText("bms.cell_map.hint.resistance")
        }
        if groups.contains(where: { $0.temperature != nil }) {
            return pevLocalizedText("bms.cell_map.hint.temperature")
        }
        return pevLocalizedText("bms.cell_map.hint.voltage")
    }

    public var scrollableCellMapRule: String {
        guard !groups.isEmpty else {
            return topologyDisplayLabel
        }
        return pevLocalizedText("bms.cell_map.overview_rule", Int64(groups.count))
    }

    public var scrollableCellMapFocusHint: String {
        flaggedGroups.isEmpty
            ? pevLocalizedText("bms.cell_map.focus.none")
            : pevLocalizedText("bms.cell_map.focus.flagged")
    }

    private var groupVoltages: [Voltage] {
        groups.compactMap(\.voltage)
    }

    private var flaggedGroups: [BmsGroupSnapshot] {
        groups.filter { group in
            switch group.alertLevel {
            case .warning, .critical:
                true
            case .nominal, .unknown:
                false
            }
        }
    }

    private var highGroupVoltage: Voltage? {
        groupVoltages.max { left, right in
            left.value < right.value
        }
    }

    private var lowGroupVoltage: Voltage? {
        groupVoltages.min { left, right in
            left.value < right.value
        }
    }
}

/// A raw BMS reading with the source event identity used for durable storage.
public struct BmsRawVoltageObservation: Equatable, Hashable, Sendable {
    public let eventSequence: UInt64
    public let observedAtMilliseconds: UInt64
    public let observationIndex: UInt16
    public let packIndex: UInt16?
    public let packObservationIndex: UInt16?
    public let voltage: Voltage

    init(
        eventSequence: UInt64,
        observedAtMilliseconds: UInt64,
        observationIndex: UInt16,
        packIndex: UInt16?,
        packObservationIndex: UInt16?,
        voltage: Voltage
    ) {
        self.eventSequence = eventSequence
        self.observedAtMilliseconds = observedAtMilliseconds
        self.observationIndex = observationIndex
        self.packIndex = packIndex
        self.packObservationIndex = packObservationIndex
        self.voltage = voltage
    }

    fileprivate init(_ dto: MobileBmsRawVoltageObservationDto) {
        self.init(
            eventSequence: dto.eventSequence,
            observedAtMilliseconds: dto.observedAtMilliseconds,
            observationIndex: dto.observationIndex,
            packIndex: dto.packIndex,
            packObservationIndex: dto.packObservationIndex,
            voltage: dto.voltage
        )
    }
}

private func bmsMetricValue<Value>(
    _ value: Value?,
    accessibilityUnit: String = "",
    format: (Value) -> String
) -> PevDashboardMetricValue {
    guard let value else { return .unavailable }
    let text = format(value)
    return .available(
        display: text,
        accessibility: accessibilityUnit.isEmpty ? text : "\(text) \(accessibilityUnit)"
    )
}

public func bmsVoltageMetricValue(_ voltage: Voltage?) -> PevDashboardMetricValue {
    bmsMetricValue(voltage) {
        RideUnits.voltageText(millivolts: $0.value, fractionDigits: 3)
    }
}

public func bmsPackVoltageMetricValue(_ voltage: Voltage?) -> PevDashboardMetricValue {
    bmsMetricValue(voltage) {
        RideUnits.voltageText(millivolts: $0.value)
    }
}

public func bmsVoltageSagMetricValue(_ voltageSag: VoltageDelta?) -> PevDashboardMetricValue {
    bmsMetricValue(voltageSag) {
        RideUnits.decimalString(abs(Double($0.value)) / 1_000.0, fractionDigits: 1)
    }
}

public func bmsBatteryCurrentMetricValue(_ current: BatteryCurrent?) -> PevDashboardMetricValue {
    bmsMetricValue(current) {
        $0.displayText
    }
}

public func bmsTemperatureMetricValue(_ temperature: Temperature?) -> PevDashboardMetricValue {
    bmsMetricValue(temperature) {
        RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 1)
    }
}

private func bmsPageMetricValue(
    selector: UInt8?,
    tag: UInt16?,
    kind: String?
) -> PevDashboardMetricValue {
    var parts: [String] = []
    if let kind {
        parts.append(kind)
    }
    if let tag {
        parts.append(String(format: "0x%02x", Int(tag)))
    }
    if let selector {
        parts.append("#\(selector)")
    }
    guard !parts.isEmpty else { return .unavailable }
    let text = parts.joined(separator: " ")
    return .status(display: text, accessibility: text)
}

public enum SessionDebugRowRole: Equatable, Hashable, Sendable {
    case data
    case transportMetadata
}

public struct SessionDebugRow: Equatable, Hashable, Sendable {
    public let id: String
    public let label: String
    public let metricValue: PevDashboardMetricValue
    public let role: SessionDebugRowRole

    public init(
        id: String,
        label: String,
        metricValue: PevDashboardMetricValue,
        role: SessionDebugRowRole = .data
    ) {
        self.id = id
        self.label = label
        self.metricValue = metricValue
        self.role = role
    }

}

extension ReadbackAvailability {
    public var displayText: String {
        switch self {
        case .available:
            pevLocalizedText("readback.availability.available")
        case .unavailable:
            pevLocalizedText("readback.availability.unavailable")
        case .unsupported:
            pevLocalizedText("readback.availability.unsupported")
        }
    }
}

extension VerificationState {
    public var displayText: String {
        switch self {
        case .unverified:
            pevLocalizedText("verification.unverified")
        case .inferred:
            pevLocalizedText("verification.inferred")
        case .sourceVerified:
            pevLocalizedText("verification.source_verified")
        case .hardwareVerified:
            pevLocalizedText("verification.hardware_verified")
        case .sourceAndHardwareVerified:
            pevLocalizedText("verification.source_and_hardware_verified")
        }
    }
}

public struct RideDisplayState: Equatable, Hashable, Sendable {
    public let speed: SpeedReadout
    public let telemetry: TelemetrySnapshot?
    public let notificationCount: UInt64
    public let lastUpdate: MonotonicMilliseconds?
    /// Current Rust recording facts; contains no route geometry or storage rows.
    public let logicalRide: MobileRideMapSnapshotDto?

    public init(
        speed: SpeedReadout = SpeedReadout(millimetersPerSecond: nil),
        telemetry: TelemetrySnapshot? = nil,
        notificationCount: UInt64 = 0,
        lastUpdate: MonotonicMilliseconds? = nil,
        logicalRide: MobileRideMapSnapshotDto? = nil
    ) {
        self.speed = speed
        self.telemetry = telemetry
        self.notificationCount = notificationCount
        self.lastUpdate = lastUpdate
        self.logicalRide = logicalRide
    }

    func withLogicalRide(_ snapshot: MobileRideMapSnapshotDto?) -> Self {
        Self(
            speed: speed, telemetry: telemetry, notificationCount: notificationCount,
            lastUpdate: lastUpdate, logicalRide: snapshot)
    }

    public var debugRows: [SessionDebugRow] {
        [
            SessionDebugRow(
                id: "Notifications",
                label: "Notifications",
                metricValue: .status(
                    display: "\(notificationCount)",
                    accessibility: "\(notificationCount)"
                )
            ),
            SessionDebugRow(
                id: "Last update",
                label: "Last update",
                metricValue: .status(display: lastUpdateText, accessibility: lastUpdateText)
            ),
        ]
    }

    public func reducing(
        _ step: CoreBluetoothSessionStep,
        receivedAt: MonotonicMilliseconds
    ) -> RideDisplayState {
        reducing(snapshot: step.snapshot, receivedAt: receivedAt)
    }

    public func reducing(
        snapshot: TelemetrySnapshot?,
        receivedAt: MonotonicMilliseconds
    ) -> RideDisplayState {
        reducing(snapshot: snapshot, receivedAt: receivedAt, notificationCount: notificationCount + 1)
    }

    func reducingLinkUpSnapshot(
        _ snapshot: TelemetrySnapshot?,
        receivedAt: MonotonicMilliseconds
    ) -> RideDisplayState {
        guard let snapshot, snapshot.at != nil else { return self }
        return reducing(snapshot: snapshot, receivedAt: receivedAt, notificationCount: notificationCount)
    }

    private func reducing(
        snapshot: TelemetrySnapshot?,
        receivedAt: MonotonicMilliseconds,
        notificationCount: UInt64
    ) -> RideDisplayState {
        let nextSpeed: SpeedReadout
        if let snapshot, snapshot.speed != nil {
            nextSpeed = SpeedReadout(snapshot: snapshot)
        } else {
            nextSpeed = speed
        }
        return RideDisplayState(
            speed: nextSpeed,
            telemetry: snapshot ?? telemetry,
            notificationCount: notificationCount,
            lastUpdate: receivedAt,
            logicalRide: logicalRide
        )
    }

    private var lastUpdateText: String {
        lastUpdate.map { "\($0.rawValue) ms" } ?? "never"
    }
}

enum RideDisplayUpdateKind {
    case linkUp
    case notification
}

public enum EucRideMetricApplicability: Equatable, Hashable, Sendable {
    case available
    case unavailable
    case notApplicable
}

public enum EucRideTelemetryAvailability: Equatable, Hashable, Sendable {
    case unavailable
    case waitingForValues
    case populated
}

public enum EucRideUpdateFreshness: Equatable, Hashable, Sendable {
    case unavailable
    case fresh
    case stale
}

public enum RideTelemetryFreshnessPolicy {
    public static let staleAfter = MonotonicMilliseconds(2_000)
}

public struct EucRideUpdateAge: Equatable, Hashable, Sendable {
    public let elapsed: MonotonicMilliseconds?
    public let freshness: EucRideUpdateFreshness

    public init(elapsed: MonotonicMilliseconds?, freshness: EucRideUpdateFreshness) {
        self.elapsed = elapsed
        self.freshness = freshness
    }
}

public func rideUpdateAge(
    updatedAt: MonotonicMilliseconds?,
    at now: MonotonicMilliseconds,
    staleAfter staleThreshold: MonotonicMilliseconds
) -> EucRideUpdateAge {
    guard let updatedAt else {
        return EucRideUpdateAge(elapsed: nil, freshness: .unavailable)
    }

    let elapsed = now.elapsed(since: updatedAt)
    let freshness: EucRideUpdateFreshness = elapsed.rawValue > staleThreshold.rawValue ? .stale : .fresh
    return EucRideUpdateAge(elapsed: elapsed, freshness: freshness)
}

public enum EucRideWarningSeverity: Equatable, Hashable, Sendable {
    case normal
    case caution
    case reduceAcceleration
    case limpHome
    case unavailable
    case failed
}

public struct EucRideWarningState: Equatable, Hashable, Sendable {
    public let severity: EucRideWarningSeverity
    public let title: String
    public let detail: String

    public init(severity: EucRideWarningSeverity, title: String, detail: String) {
        self.severity = severity
        self.title = title
        self.detail = detail
    }
}

public enum EucRideVisibleField: Equatable, Hashable, Sendable {
    case status
    case speed
    case chargeEstimate
    case updateAge
    case pwmHeadroom
    case sagAdjustedEnergy
    case packVoltage
    case power
    case thermal
    case warningState
    case voltageSag
    case regenPower
    case limpHomeRange
    case tabs
}

public enum EucRideVisibleFieldSource: Equatable, Hashable, Sendable {
    case sessionState
    case liveTelemetry
    case derivedTelemetry
    case explicitlyUnavailable
    case notApplicable
    case staticNavigation
}

public struct EucRideVisibleFieldCoverage: Equatable, Hashable, Sendable {
    public let field: EucRideVisibleField
    public let source: EucRideVisibleFieldSource

    public init(field: EucRideVisibleField, source: EucRideVisibleFieldSource) {
        self.field = field
        self.source = source
    }
}

public enum EucRideLiveValidationField: String, Equatable, Hashable, Sendable {
    case livePhase
    case updateAge
    case speed
    case packVoltage
    case power
    case pwm
    case thermal
}

public typealias ControllerOnlyEstimateConfidence = MobileControllerBatteryConfidenceDto
public typealias ControllerOnlyEstimateDetail = MobileControllerBatteryEstimateDetailDto

public struct BmsNoDataPresentation: Equatable, Hashable, Sendable {
    public let controllerEstimateMetricValue: PevDashboardMetricValue
    public let controllerEstimateDetail: ControllerOnlyEstimateDetail
    public let controllerConfidence: ControllerOnlyEstimateConfidence
    public let packVoltageMetricValue: PevDashboardMetricValue
    public let rideSagMetricValue: PevDashboardMetricValue
    public let loadMetricValue: PevDashboardMetricValue

    public init(snapshot: BmsSnapshot, rideState: EucRideScreenState?) {
        let fallback = MobileControllerBatteryReadingsDto(
            reportedLevel: snapshot.energyPercent, estimatedLevel: nil,
            voltage: snapshot.voltage, current: snapshot.current, voltageSag: nil)
        let input: MobileControllerBatteryInputDto =
            rideState.map {
                .live(telemetry: $0.controllerBatteryReadings, snapshot: fallback)
            } ?? .snapshot(readings: fallback)
        let projection = mobileControllerBatteryProjection(input: input)
        controllerEstimateMetricValue = bmsMetricValue(projection.level) {
            RideUnits.decimalString(Double($0.value), fractionDigits: 0)
        }
        controllerEstimateDetail = projection.detail
        controllerConfidence = projection.confidence
        packVoltageMetricValue = bmsPackVoltageMetricValue(projection.voltage)
        rideSagMetricValue = bmsVoltageSagMetricValue(projection.voltageSag)
        loadMetricValue = bmsBatteryCurrentMetricValue(projection.current)
    }
}

extension BmsSnapshot {
    public func noDataPresentation(rideState: EucRideScreenState?) -> BmsNoDataPresentation {
        BmsNoDataPresentation(snapshot: self, rideState: rideState)
    }
}

public struct EucRideScreenState: Equatable, Hashable, Sendable {
    public let phase: SessionConnectionPhase
    public let displayState: RideDisplayState

    public init(phase: SessionConnectionPhase, displayState: RideDisplayState) {
        self.phase = phase
        self.displayState = displayState
    }

    public var telemetry: TelemetrySnapshot? {
        displayState.telemetry
    }

    public var operatingState: RideOperatingState {
        telemetry?.operatingState ?? .unknown
    }

    public var telemetryAvailability: EucRideTelemetryAvailability {
        guard let telemetry else {
            return .unavailable
        }

        return telemetry.hasVisibleRideValues ? .populated : .waitingForValues
    }

    public var pwmHeadroomApplicability: EucRideMetricApplicability {
        switch telemetry?.pwmHeadroomValue {
        case .available: .available
        case .notApplicable: .notApplicable
        case .unavailable, nil: .unavailable
        }
    }

    public var pwmHeadroomPermille: Int? {
        guard case .available(let permille) = telemetry?.pwmHeadroomValue else { return nil }
        return Int(permille)
    }

    public var pwmHeadroomMetricValue: PevDashboardMetricValue {
        switch pwmHeadroomApplicability {
        case .available:
            guard let pwmHeadroomPermille else {
                return .unavailable
            }

            let value = RideUnits.permillePercentText(pwmHeadroomPermille) + "%"
            return .available(display: value, accessibility: value)
        case .notApplicable:
            let value = pevLocalizedText("metric.availability.not_applicable")
            return .status(display: value, accessibility: value)
        case .unavailable:
            return .unavailable
        }
    }

    public var pwmHeadroomProgress: Double? {
        pwmHeadroomPermille.map { Double($0) / 1_000.0 }
    }

    public var regenerationPower: Power? {
        guard telemetry?.powerFlow == .regeneration else {
            return nil
        }

        return telemetry?.powerPresentation.power
    }

    public var voltageSag: VoltageDelta? {
        telemetry?.voltageSag
    }

    public var chargeEstimate: ChargeEstimateState {
        telemetry?.chargeEstimate ?? .missingProfile
    }

    public var limpHomeRange: Distance? {
        telemetry?.limpHomeRange
    }

    public var limpHomeRangeMetricValue: PevDashboardMetricValue {
        guard let limpHomeRange else { return .unavailable }
        let text = RideUnits.distanceText(
            millimetres: limpHomeRange.value,
            unit: RideUnits.distanceUnit(forSpeedUnit: speedUnit),
            fractionDigits: 1
        )
        return .available(display: text, accessibility: text)
    }

    fileprivate var controllerBatteryReadings: MobileControllerBatteryReadingsDto {
        MobileControllerBatteryReadingsDto(
            reportedLevel: telemetry?.batteryLevelReported,
            estimatedLevel: telemetry?.batteryLevelEstimated,
            voltage: telemetry?.voltage, current: telemetry?.batteryCurrent,
            voltageSag: telemetry?.voltageSag)
    }

    private var controllerBatteryProjection: MobileControllerBatteryProjectionDto {
        mobileControllerBatteryProjection(
            input: .live(
                telemetry: controllerBatteryReadings,
                snapshot: MobileControllerBatteryReadingsDto(
                    reportedLevel: nil, estimatedLevel: nil, voltage: nil, current: nil, voltageSag: nil)))
    }

    public var controllerOnlyEstimatePercent: BatteryLevel? {
        controllerBatteryProjection.level
    }

    public var controllerOnlyEstimateDetail: ControllerOnlyEstimateDetail {
        controllerBatteryProjection.detail
    }

    public var controllerOnlyConfidence: ControllerOnlyEstimateConfidence {
        controllerBatteryProjection.confidence
    }

    public func updateAge(
        at now: MonotonicMilliseconds,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> EucRideUpdateAge {
        rideUpdateAge(
            updatedAt: telemetry?.at ?? displayState.lastUpdate,
            at: now,
            staleAfter: staleThreshold
        )
    }

    /// Severity alone, without localized titles or details.
    ///
    /// Per-packet coalescing needs the severity; building the full warning state there would
    /// resolve several localized strings for every raw notification.
    public var warningSeverity: EucRideWarningSeverity {
        switch phase {
        case .failed:
            return .failed
        case .live where telemetryAvailability == .populated:
            return shouldReduceAcceleration ? .reduceAcceleration : .normal
        case .live where telemetryAvailability == .waitingForValues:
            return .caution
        case .live:
            return .unavailable
        case .connecting, .discoveringServices, .subscribing:
            return .caution
        case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning:
            return .unavailable
        }
    }

    public var warningState: EucRideWarningState {
        switch phase {
        case .failed(let failure):
            return EucRideWarningState(
                severity: .failed,
                title: pevLocalizedText("euc.warning.connection_failed"),
                detail: failure.displayText
            )
        case .live where telemetryAvailability == .populated:
            if shouldReduceAcceleration {
                return EucRideWarningState(
                    severity: .reduceAcceleration,
                    title: pevLocalizedText("euc.warning.reduce_acceleration"),
                    detail: pevLocalizedText("euc.warning.low_pwm_headroom")
                )
            }

            return EucRideWarningState(
                severity: .normal,
                title: pevLocalizedText("euc.warning.telemetry_live"),
                detail: telemetry?.speed == nil
                    ? pevLocalizedText("euc.warning.waiting_for_speed")
                    : pevLocalizedText("euc.warning.live_telemetry_detail")
            )
        case .live where telemetryAvailability == .waitingForValues:
            return EucRideWarningState(
                severity: .caution,
                title: pevLocalizedText("euc.warning.waiting_for_telemetry"),
                detail: pevLocalizedText("euc.warning.subscribed_no_values")
            )
        case .live:
            return EucRideWarningState(
                severity: .unavailable,
                title: pevLocalizedText("euc.warning.telemetry_unavailable"),
                detail: pevLocalizedText("euc.warning.no_live_snapshot")
            )
        case .connecting, .discoveringServices, .subscribing:
            return EucRideWarningState(
                severity: .caution,
                title: phaseText,
                detail: pevLocalizedText("euc.warning.waiting_for_live_telemetry")
            )
        case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning:
            return EucRideWarningState(
                severity: .unavailable,
                title: phaseText,
                detail: pevLocalizedText("euc.warning.screen_inactive")
            )
        }
    }

    public func warningState(
        at now: MonotonicMilliseconds,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> EucRideWarningState {
        let age = updateAge(at: now, staleAfter: staleThreshold)
        if phase == .live, age.freshness == .stale, let elapsed = age.elapsed {
            let elapsedDescription = Duration.seconds(Double(elapsed.rawValue) / 1_000)
                .formatted(
                    .units(
                        allowed: [.hours, .minutes, .seconds],
                        width: .wide,
                        maximumUnitCount: 1
                    )
                )
            return EucRideWarningState(
                severity: .caution,
                title: pevLocalizedText("euc.warning.telemetry_stale"),
                detail: pevLocalizedText("euc.warning.last_update", elapsedDescription)
            )
        }
        return warningState
    }

    public var phaseText: String {
        phase.displayText
    }

    public var statusText: String {
        guard phase == .live else {
            return phaseText
        }

        switch operatingState {
        case .parked:
            return pevLocalizedText("euc.status.parked")
        case .standing:
            return pevLocalizedText("euc.status.standing")
        case .riding:
            return pevLocalizedText("euc.status.riding")
        case .charging:
            return pevLocalizedText("euc.status.charging")
        case .unknown:
            return pevLocalizedText("euc.connection.live")
        }
    }

    public var speedText: String {
        displayState.speed.displayValue
    }

    public var speedUnit: String {
        displayState.speed.displayUnit
    }

    public var visibleFieldCoverage: [EucRideVisibleFieldCoverage] {
        [
            EucRideVisibleFieldCoverage(field: .status, source: .sessionState),
            EucRideVisibleFieldCoverage(field: .speed, source: speedCoverage),
            EucRideVisibleFieldCoverage(field: .chargeEstimate, source: chargeEstimateCoverage),
            EucRideVisibleFieldCoverage(field: .updateAge, source: updateAgeCoverage),
            EucRideVisibleFieldCoverage(field: .pwmHeadroom, source: pwmHeadroomCoverage),
            EucRideVisibleFieldCoverage(field: .sagAdjustedEnergy, source: .explicitlyUnavailable),
            EucRideVisibleFieldCoverage(
                field: .packVoltage,
                source: telemetry?.voltage == nil ? .explicitlyUnavailable : .liveTelemetry
            ),
            EucRideVisibleFieldCoverage(field: .power, source: powerCoverage),
            EucRideVisibleFieldCoverage(field: .thermal, source: thermalCoverage),
            EucRideVisibleFieldCoverage(field: .warningState, source: .sessionState),
            EucRideVisibleFieldCoverage(field: .voltageSag, source: voltageSagCoverage),
            EucRideVisibleFieldCoverage(field: .regenPower, source: regenerationPowerCoverage),
            EucRideVisibleFieldCoverage(field: .limpHomeRange, source: limpHomeRangeCoverage),
            EucRideVisibleFieldCoverage(field: .tabs, source: .staticNavigation),
        ]
    }

    public var liveValidationMissingFields: [EucRideLiveValidationField] {
        var missing: [EucRideLiveValidationField] = []

        if phase != .live {
            missing.append(.livePhase)
        }
        if telemetry?.at == nil && displayState.lastUpdate == nil {
            missing.append(.updateAge)
        }
        if telemetry?.speed == nil {
            missing.append(.speed)
        }
        if telemetry?.voltage == nil {
            missing.append(.packVoltage)
        }
        if telemetry?.powerPresentation.power == nil {
            missing.append(.power)
        }
        if telemetry?.pwm == nil {
            missing.append(.pwm)
        }
        if telemetry?.hasTemperature != true {
            missing.append(.thermal)
        }

        return missing
    }

    public var isLiveValidationReady: Bool {
        liveValidationMissingFields.isEmpty
    }

    private var speedCoverage: EucRideVisibleFieldSource {
        displayState.speed.millimetersPerSecond == nil ? .explicitlyUnavailable : .liveTelemetry
    }

    private var updateAgeCoverage: EucRideVisibleFieldSource {
        telemetry?.at == nil && displayState.lastUpdate == nil ? .explicitlyUnavailable : .liveTelemetry
    }

    private var shouldReduceAcceleration: Bool {
        telemetry?.riderDashboardProjection.accelerationGuidance == .reduceAcceleration
    }

    private var pwmHeadroomCoverage: EucRideVisibleFieldSource {
        switch pwmHeadroomApplicability {
        case .available:
            .derivedTelemetry
        case .unavailable:
            .explicitlyUnavailable
        case .notApplicable:
            .notApplicable
        }
    }

    private var powerCoverage: EucRideVisibleFieldSource {
        guard let telemetry else {
            return .explicitlyUnavailable
        }
        if case .calculatedPackCurrent = telemetry.powerPresentation {
            return .derivedTelemetry
        }
        if case .reported = telemetry.powerPresentation {
            return .liveTelemetry
        }
        return .explicitlyUnavailable
    }

    private var regenerationPowerCoverage: EucRideVisibleFieldSource {
        regenerationPower == nil ? .explicitlyUnavailable : .derivedTelemetry
    }

    private var voltageSagCoverage: EucRideVisibleFieldSource {
        voltageSag == nil ? .explicitlyUnavailable : .derivedTelemetry
    }

    private var chargeEstimateCoverage: EucRideVisibleFieldSource {
        switch chargeEstimate.kind {
        case .full, .balancing, .available, .collectingSamples:
            .derivedTelemetry
        case .unavailable, .stale, .failed:
            .explicitlyUnavailable
        }
    }

    private var limpHomeRangeCoverage: EucRideVisibleFieldSource {
        limpHomeRange == nil ? .explicitlyUnavailable : .derivedTelemetry
    }

    private var thermalCoverage: EucRideVisibleFieldSource {
        guard let telemetry else {
            return .explicitlyUnavailable
        }
        return telemetry.hasTemperature ? .liveTelemetry : .explicitlyUnavailable
    }
}

extension TelemetrySnapshot {
    public var hasVisibleRideValues: Bool {
        mobileRideHasReadings(
            values: MobileRideReadingPresence(
                speed: speed != nil,
                voltage: voltage != nil,
                batteryCurrent: batteryCurrent != nil,
                motorCurrent: motorCurrent != nil,
                power: power != nil,
                controllerTemperature: controllerTemperature != nil,
                motorTemperature: motorTemperature != nil,
                batteryTemperature: batteryTemperature != nil,
                pwm: pwm != nil,
                footpad: footpad != nil,
                pitch: pitch != nil,
                roll: roll != nil,
                reportedLevel: batteryLevelReported != nil,
                estimatedLevel: batteryLevelEstimated != nil
            ))
    }

    fileprivate var hasTemperature: Bool {
        controllerTemperature != nil || motorTemperature != nil || batteryTemperature != nil
    }
}

public enum SessionConnectionFailure: Equatable, Hashable, Sendable {
    case missingNotifyChannel
    case missingWriteChannel
    case sessionFailed(String)
    case connectFailed(String)
    case serviceDiscoveryFailed(String)
    case characteristicDiscoveryFailed(String)
    case notificationFailed(String)
    case notificationIngestFailed(String)
    case identificationFailed(IdentificationProbeFailure)

    public var displayText: String {
        switch self {
        case .missingNotifyChannel:
            pevLocalizedText("euc.failure.missing_notify_channel")
        case .missingWriteChannel:
            pevLocalizedText("euc.failure.missing_write_channel")
        case .sessionFailed(let message):
            pevLocalizedText("euc.failure.session", message)
        case .connectFailed(let message):
            pevLocalizedText("euc.failure.connect", message)
        case .serviceDiscoveryFailed(let message):
            pevLocalizedText("euc.failure.service_discovery", message)
        case .characteristicDiscoveryFailed(let message):
            pevLocalizedText("euc.failure.characteristic_discovery", message)
        case .notificationFailed(let message):
            pevLocalizedText("euc.failure.notification", message)
        case .notificationIngestFailed(let message):
            pevLocalizedText("euc.failure.notification_ingest", message)
        case .identificationFailed(let failure):
            failure.displayText
        }
    }
}

extension IdentificationProbeFailure {
    public var displayText: String {
        switch self {
        case .timedOut:
            pevLocalizedText("euc.failure.identification_timeout")
        case .malformedResponse:
            pevLocalizedText("euc.failure.identification_malformed")
        case .conflictingEvidence:
            pevLocalizedText("euc.failure.identification_conflict")
        case .unsupported:
            pevLocalizedText("euc.failure.identification_unsupported")
        }
    }
}

public struct SessionConnectionRetry: Equatable, Hashable, Sendable {
    public let platformIdentifier: String
    public let attempt: Int
    public let deadline: MonotonicMilliseconds
    public let failure: SessionConnectionFailure

    public init(
        platformIdentifier: String,
        attempt: Int,
        deadline: MonotonicMilliseconds,
        failure: SessionConnectionFailure
    ) {
        self.platformIdentifier = platformIdentifier
        self.attempt = attempt
        self.deadline = deadline
        self.failure = failure
    }
}

public enum SessionConnectionPhase: Equatable, Hashable, Sendable {
    case starting
    case bluetoothPermissionDenied
    case bluetoothUnavailable(rawState: Int)
    case scanning
    case connecting(model: ElectricUnicycleModel)
    case discoveringServices
    case subscribing
    case live
    case failed(SessionConnectionFailure)

    public var displayText: String {
        switch self {
        case .starting:
            pevLocalizedText("euc.connection.starting")
        case .bluetoothPermissionDenied:
            pevLocalizedText("euc.connection.permission_denied")
        case .bluetoothUnavailable(let rawState):
            pevLocalizedText("euc.connection.unavailable", rawState)
        case .scanning:
            pevLocalizedText("euc.connection.scanning")
        case .connecting(let model):
            pevLocalizedText("euc.connection.connecting", model.displayName)
        case .discoveringServices:
            pevLocalizedText("euc.connection.discovering_services")
        case .subscribing:
            pevLocalizedText("euc.connection.subscribing")
        case .live:
            pevLocalizedText("euc.connection.live")
        case .failed(let failure):
            failure.displayText
        }
    }
}

public struct ParserDiagnostics: Equatable, Hashable, Sendable {
    public let droppedBytes: UInt64
    public let resyncs: UInt64
    public let malformedFrames: UInt64
    public let badChecksums: UInt64
    public let timeouts: UInt64
    public let oversizedFrames: UInt64
    public let unmatchedReplies: UInt64

    fileprivate init(_ dto: MobileParserDiagnosticsDto) {
        self.droppedBytes = dto.droppedBytes.bytes
        self.resyncs = dto.resyncs.count
        self.malformedFrames = dto.malformedFrames.count
        self.badChecksums = dto.badChecksums.count
        self.timeouts = dto.timeouts.count
        self.oversizedFrames = dto.oversizedFrames.count
        self.unmatchedReplies = dto.unmatchedReplies.count
    }
}

public enum CommandRefusalReason: Equatable, Hashable, Sendable {
    case wrongSafetyClass
    case missingArm
    case wrongModel
    case expiredArm
    case currentLimitExceeded
    case unsupportedCommand
    case busy

    fileprivate init(_ dto: MobileControlRefusalReasonDto) {
        switch dto {
        case .wrongSafetyClass:
            self = .wrongSafetyClass
        case .missingArm:
            self = .missingArm
        case .wrongModel:
            self = .wrongModel
        case .expiredArm:
            self = .expiredArm
        case .currentLimitExceeded:
            self = .currentLimitExceeded
        case .unsupportedCommand:
            self = .unsupportedCommand
        case .busy:
            self = .busy
        }
    }
}

public enum CutoutSessionError: Error, Equatable, Sendable {
    case commandRefused(CommandRefusalReason?)
    case unsupportedFalconProfile
    case unexpectedStepError(String?)

    init(_ dto: MobileSessionStepErrorDto) {
        switch dto.kind {
        case .commandRefused:
            self = .commandRefused(
                dto.reason.map(CommandRefusalReason.init)
            )
        case .unsupportedFalconProfile:
            self = .unsupportedFalconProfile
        }
    }
}

public enum ElectricUnicycleModel: Equatable, Hashable, Sendable {
    case aero
    case falcon
}

extension ElectricUnicycleModel {
    public init(_ dto: DiscoveryElectricUnicycleModel) {
        switch dto {
        case .aero:
            self = .aero
        case .falcon:
            self = .falcon
        }
    }

    public var displayName: String {
        switch self {
        case .aero:
            "Aero"
        case .falcon:
            "Falcon"
        }
    }
    public var dto: DiscoveryElectricUnicycleModel {
        switch self {
        case .aero:
            .aero
        case .falcon:
            .falcon
        }
    }
}

protocol VoltageSagModelDatabase {
    func voltageSagModel(deviceIdentity: String) throws -> MobileVoltageSagModelDto?
    func saveVoltageSagModel(
        deviceIdentity: String, model: MobileVoltageSagModelDto, learnedAtMilliseconds: UInt64
    ) throws
    func removeVoltageSagModel(deviceIdentity: String) throws
}

extension RideDatabaseHandle: VoltageSagModelDatabase {}

/// Persists per-device learned voltage-sag models in the Rust database with legacy `UserDefaults`
/// migration and tombstone cleanup.
struct VoltageSagModelStore {
    private struct Record: Codable {
        let schemaVersion: UInt16
        let deviceIdentity: String
        let effectiveResistanceMilliohms: UInt32
        let observations: UInt16
        let hardwareVerified: Bool
        let lastLearnedWallClockMilliseconds: Int64
    }

    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "voltage-sag")
    private static let keyPrefix = "io.cutout.voltage-sag.v1."
    private let defaults: UserDefaults
    private let database: (any VoltageSagModelDatabase)?

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.database = defaults === UserDefaults.standard ? RustPersistenceStore.shared : nil
    }

    init(database: any VoltageSagModelDatabase, defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.database = database
    }

    /// Loads the stored voltage-sag model for `deviceIdentity`, migrating any legacy `UserDefaults`
    /// entry or clearing pending tombstones when a database is present.
    func load(for deviceIdentity: String) -> MobileVoltageSagModelDto? {
        guard !deviceIdentity.isEmpty else { return nil }
        let key = Self.keyPrefix + deviceIdentity
        if let database {
            if let data = defaults.data(forKey: key) {
                if data.isEmpty {
                    do {
                        try database.removeVoltageSagModel(deviceIdentity: deviceIdentity)
                        defaults.removeObject(forKey: key)
                    } catch {
                        Self.logger.error(
                            "Failed to apply pending voltage-sag tombstone for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
                        )
                    }
                    return nil
                }
                guard let (model, learnedAtMilliseconds) = decodeLegacyModel(from: data, deviceIdentity: deviceIdentity)
                else {
                    return nil
                }
                do {
                    try database.saveVoltageSagModel(
                        deviceIdentity: deviceIdentity,
                        model: model,
                        learnedAtMilliseconds: learnedAtMilliseconds
                    )
                    defaults.removeObject(forKey: key)
                } catch {
                    Self.logger.error(
                        "Failed to migrate legacy voltage-sag model for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
                    )
                }
                return model
            }
            do {
                return try database.voltageSagModel(deviceIdentity: deviceIdentity)
            } catch {
                Self.logger.error(
                    "Failed to load voltage-sag model for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
                )
                return nil
            }
        }
        guard let data = defaults.data(forKey: key) else { return nil }
        return decodeLegacyModel(from: data, deviceIdentity: deviceIdentity)?.model
    }

    /// Persists the learned voltage-sag model for `deviceIdentity`, falling back to `UserDefaults`
    /// if the database write fails.
    @discardableResult
    func save(_ model: MobileVoltageSagModelDto, for deviceIdentity: String) -> Bool {
        guard !deviceIdentity.isEmpty else { return false }
        guard let learnedAtMilliseconds = unixMilliseconds(for: Date()) else {
            Self.logger.error(
                "Wall clock cannot supply a valid persistence timestamp for voltage-sag model \(deviceIdentity, privacy: .private)"
            )
            return false
        }
        let key = Self.keyPrefix + deviceIdentity
        if let database {
            do {
                try database.saveVoltageSagModel(
                    deviceIdentity: deviceIdentity,
                    model: model,
                    learnedAtMilliseconds: learnedAtMilliseconds
                )
                defaults.removeObject(forKey: key)
                return true
            } catch {
                Self.logger.error(
                    "Failed to save voltage-sag model for \(deviceIdentity, privacy: .private) to database; writing fallback record: \(String(describing: error), privacy: .public)"
                )
                return saveLegacyRecord(model, for: deviceIdentity, learnedAtMilliseconds: learnedAtMilliseconds)
            }
        }
        return saveLegacyRecord(model, for: deviceIdentity, learnedAtMilliseconds: learnedAtMilliseconds)
    }

    /// Removes the stored voltage-sag model for `deviceIdentity`, recording a tombstone if
    /// database deletion fails so stale data cannot reappear on reload.
    func remove(for deviceIdentity: String) throws {
        guard !deviceIdentity.isEmpty else { return }
        let key = Self.keyPrefix + deviceIdentity
        if let database {
            do {
                try database.removeVoltageSagModel(deviceIdentity: deviceIdentity)
                defaults.removeObject(forKey: key)
            } catch {
                Self.logger.error(
                    "Failed to remove voltage-sag model for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
                )
                defaults.set(Data(), forKey: key)
                throw error
            }
            return
        }
        defaults.removeObject(forKey: key)
    }

    private func decodeLegacyModel(
        from data: Data,
        deviceIdentity: String
    ) -> (model: MobileVoltageSagModelDto, learnedAtMilliseconds: UInt64)? {
        let legacy: Record
        do {
            legacy = try JSONDecoder().decode(Record.self, from: data)
        } catch {
            Self.logger.error(
                "Failed to decode legacy voltage-sag record for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
            )
            return nil
        }
        guard legacy.schemaVersion == 1, legacy.deviceIdentity == deviceIdentity else {
            Self.logger.error(
                "Rejected legacy voltage-sag record with mismatched identity or schema version \(legacy.schemaVersion, privacy: .public) for \(deviceIdentity, privacy: .private)"
            )
            return nil
        }
        let model = MobileVoltageSagModelDto(
            schemaVersion: legacy.schemaVersion,
            effectiveResistanceMilliohms: legacy.effectiveResistanceMilliohms,
            observations: legacy.observations,
            hardwareVerified: legacy.hardwareVerified
        )
        return (model, UInt64(max(legacy.lastLearnedWallClockMilliseconds, 0)))
    }

    @discardableResult
    private func saveLegacyRecord(
        _ model: MobileVoltageSagModelDto,
        for deviceIdentity: String,
        learnedAtMilliseconds: UInt64
    ) -> Bool {
        let record = Record(
            schemaVersion: model.schemaVersion,
            deviceIdentity: deviceIdentity,
            effectiveResistanceMilliohms: model.effectiveResistanceMilliohms,
            observations: model.observations,
            hardwareVerified: model.hardwareVerified,
            lastLearnedWallClockMilliseconds: Int64(clamping: learnedAtMilliseconds)
        )
        do {
            let data = try JSONEncoder().encode(record)
            defaults.set(data, forKey: Self.keyPrefix + deviceIdentity)
            return true
        } catch {
            Self.logger.error(
                "Failed to encode legacy voltage-sag record for \(deviceIdentity, privacy: .private): \(String(describing: error), privacy: .public)"
            )
            return false
        }
    }
}

public final class VescReadOnlyTransportSession: @unchecked Sendable {
    private let inner: VescReadOnlySession
    private let chargeEstimator = MobileChargeEstimator()
    private var chargeEstimateState = ChargeEstimateState.missingProfile

    public init() {
        self.inner = VescReadOnlySession()
    }

    public init(boardProfile: VescBoardProfile) {
        self.inner = VescReadOnlySession.withBoardProfile(boardProfile: boardProfile)
        chargeEstimator.configureVescBoardProfile(boardProfile: boardProfile)
    }

    public var diagnostics: ParserDiagnostics {
        ParserDiagnostics(inner.diagnostics())
    }

    public var currentSnapshot: TelemetrySnapshot {
        TelemetrySnapshot(inner.currentSnapshot(), chargeEstimate: chargeEstimateState)
    }

    public var chargeEstimate: ChargeEstimateState {
        chargeEstimateState
    }

    public func configureChargeEstimate(profile: ChargeEstimateProfile) {
        chargeEstimator.configureProfile(profile: profile.dto)
        refreshChargeEstimate(at: currentSnapshot.at ?? MonotonicMilliseconds(0))
    }

    public func clearChargeEstimateProfile() {
        chargeEstimator.clearProfile()
        chargeEstimateState = .missingProfile
    }

    public func linkUp(
        at monotonicMilliseconds: MonotonicMilliseconds,
        writeLimit: TransportWriteLimitBytes
    ) throws -> [SessionAction] {
        try step(.linkUp, at: monotonicMilliseconds, writeLimit: writeLimit)
    }

    public func ingestNotificationActions(
        _ bytes: Data,
        channel: Data,
        at monotonicMilliseconds: MonotonicMilliseconds
    ) throws -> [SessionAction] {
        try step(.notification, at: monotonicMilliseconds, channel: channel, bytes: bytes)
    }

    fileprivate func tick(at monotonicMilliseconds: MonotonicMilliseconds) throws -> [SessionAction] {
        try step(.tick, at: monotonicMilliseconds)
    }
    fileprivate func step(
        _ kind: MobileSessionInputKindDto,
        at monotonicMilliseconds: MonotonicMilliseconds,
        writeLimit: TransportWriteLimitBytes? = nil,
        channel: Data = Data(),
        bytes: Data = Data()
    ) throws -> [SessionAction] {
        let result = inner.ingestChecked(
            input: MobileSessionInputDto(
                kind: kind,
                monotonicMs: monotonicMilliseconds.dto,
                maxWriteLen: writeLimit?.dto,
                channel: channel,
                bytes: bytes
            ))
        if let error = result.error {
            throw CutoutSessionError(error)
        }
        let actions = result.outputs.map(SessionAction.init)
        if kind == .linkDown {
            chargeEstimator.reset()
            chargeEstimateState = .missingProfile
        } else {
            refreshChargeEstimate(at: monotonicMilliseconds)
        }
        return actions
    }

    private func refreshChargeEstimate(at monotonicMilliseconds: MonotonicMilliseconds) {
        chargeEstimateState = ChargeEstimateState(
            chargeEstimator.update(
                input: MobileChargeEstimateInputDto(
                    at: monotonicMilliseconds.dto,
                    snapshot: inner.currentSnapshot(),
                    freshness: MobileDurationDto(milliseconds: 30_000)
                )))
    }
}

public struct BluetoothUuid: Equatable, Hashable, Sendable {
    public let bytes: Data

    public init?(_ bytes: Data) {
        guard bytes.count == 16 else {
            return nil
        }
        self.bytes = bytes
    }

    private init(fixedBytes bytes: Data) {
        precondition(bytes.count == 16)
        self.bytes = bytes
    }

    public static let eucSerialFfe0 = bluetooth16(0xffe0)

    public static let vescSerialFff0 = bluetooth16(0xfff0)

    public static let vescNordicUartNotify = BluetoothUuid(
        fixedBytes: Data([
            0x6e, 0x40, 0x00, 0x03,
            0xb5, 0xa3,
            0xf3, 0x93,
            0xe0, 0xa9,
            0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
        ]))

    public static let vescNordicUartService = BluetoothUuid(
        fixedBytes: Data([
            0x6e, 0x40, 0x00, 0x01,
            0xb5, 0xa3,
            0xf3, 0x93,
            0xe0, 0xa9,
            0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
        ]))

    public static let backfireService = bluetooth16(0xf1f0)

    public static let backfireTelemetry = bluetooth16(0xf1f2)

    public static let vescNordicUartWrite = BluetoothUuid(
        fixedBytes: Data([
            0x6e, 0x40, 0x00, 0x02,
            0xb5, 0xa3,
            0xf3, 0x93,
            0xe0, 0xa9,
            0xe5, 0x0e, 0x24, 0xdc, 0xca, 0x9e,
        ]))

    public static func bluetooth16(_ value: UInt16) -> BluetoothUuid {
        let high = UInt8((value >> 8) & 0xff)
        let low = UInt8(value & 0xff)
        return BluetoothUuid(
            fixedBytes: Data([
                0x00, 0x00, high, low,
                0x00, 0x00,
                0x10, 0x00,
                0x80, 0x00,
                0x00, 0x80,
                0x5f, 0x9b, 0x34, 0xfb,
            ]))
    }
}

extension DiscoveryServiceUuid {
    public init(_ uuid: BluetoothUuid) {
        self.init(bytes: uuid.bytes)
    }

    public static let eucSerialFfe0 = Self(.eucSerialFfe0)
    public static let vescNordicUart = Self(.vescNordicUartService)
}

public struct CoreBluetoothPeripheralIdentifier: Equatable, Hashable, Sendable {
    public let rawValue: String

    public init(_ rawValue: String) {
        self.rawValue = rawValue
    }
}

public enum CutoutModelHint: Equatable, Hashable, Sendable {
    case unknown

    public init(deviceKind _: String?) {
        // A display label is capture provenance, never protocol identity.
        self = .unknown
    }
}

public struct CoreBluetoothManufacturerDataSummary: Equatable, Hashable, Sendable {
    public let companyIdentifier: UInt16
    public let payloadLength: UInt64

    public init(companyIdentifier: UInt16, payloadLength: UInt64) {
        self.companyIdentifier = companyIdentifier
        self.payloadLength = payloadLength
    }
}

public struct CoreBluetoothAdvertisement: Equatable, Hashable, Sendable {
    public let peripheralIdentifier: CoreBluetoothPeripheralIdentifier
    public let localName: String?
    public let advertisedServiceUuids: [BluetoothUuid]
    public let manufacturerData: [CoreBluetoothManufacturerDataSummary]
    public let rssiDbm: Int16?

    public init(
        peripheralIdentifier: CoreBluetoothPeripheralIdentifier,
        localName: String?,
        advertisedServiceUuids: [BluetoothUuid],
        manufacturerData: [CoreBluetoothManufacturerDataSummary] = [],
        rssiDbm: Int16? = nil
    ) {
        self.peripheralIdentifier = peripheralIdentifier
        self.localName = localName
        self.advertisedServiceUuids = advertisedServiceUuids
        self.manufacturerData = manufacturerData
        self.rssiDbm = rssiDbm
    }

    public var modelHint: CutoutModelHint {
        .unknown
    }
}

public enum CoreBluetoothPlannedOperation: Equatable, Hashable, Sendable {
    case subscribe(channel: BluetoothUuid)
    case writeWithoutResponse(channel: BluetoothUuid, bytes: Data)
    /// A native write carrying the Rust operation identity that owns it.
    case writeWithoutResponseWithOperationID(
        channel: BluetoothUuid,
        bytes: Data,
        operationID: UInt64
    )
    case writeWithResponse(channel: BluetoothUuid, bytes: Data)
    /// A native write-with-response carrying the Rust operation identity that owns it.
    case writeWithResponseWithOperationID(
        channel: BluetoothUuid,
        bytes: Data,
        operationID: UInt64
    )
    case disconnect
}

public struct CoreBluetoothTransportPlanner: Equatable, Hashable, Sendable {
    public let writeLimit: TransportWriteLimitBytes

    public init(writeLimit: TransportWriteLimitBytes) {
        self.writeLimit = writeLimit
    }

    public func plan(action: SessionAction) -> [CoreBluetoothPlannedOperation] {
        switch action.kind {
        case .subscribe:
            guard let channel = BluetoothUuid(action.channel) else {
                return []
            }
            return [.subscribe(channel: channel)]
        case .write:
            guard let channel = BluetoothUuid(action.channel) else {
                return []
            }
            let withResponse = action.writeMode == .withResponse
            return chunked(action.bytes, by: Int(writeLimit.rawValue)).map { bytes in
                if let operationID = action.operationID {
                    return withResponse
                        ? .writeWithResponseWithOperationID(
                            channel: channel,
                            bytes: bytes,
                            operationID: operationID
                        )
                        : .writeWithoutResponseWithOperationID(
                            channel: channel,
                            bytes: bytes,
                            operationID: operationID
                        )
                }
                return withResponse
                    ? .writeWithResponse(channel: channel, bytes: bytes)
                    : .writeWithoutResponse(channel: channel, bytes: bytes)
            }
        case .disconnect:
            return [.disconnect]
        case .event, .notificationIngest, .faultHistoryReadback, .bmsSnapshot:
            return []
        }
    }

    private func chunked(_ bytes: Data, by chunkSize: Int) -> [Data] {
        guard chunkSize > 0 else {
            return []
        }
        return stride(from: 0, to: bytes.count, by: chunkSize).map { offset in
            bytes[offset..<Swift.min(offset + chunkSize, bytes.count)]
        }.map(Data.init)
    }
}

public enum CoreBluetoothSessionEvent: Equatable, Hashable, Sendable {
    case linkUp(at: MonotonicMilliseconds)
    case notification(bytes: Data, channel: BluetoothUuid, at: MonotonicMilliseconds)
    case tick(at: MonotonicMilliseconds)
    case linkDown(at: MonotonicMilliseconds)
}

public struct CoreBluetoothSessionStep: Equatable, Hashable, Sendable {
    /// Exact Rust attempt that produced this decoded step, absent for legacy replay fixtures.
    public let connectionAttempt: ConnectionAttemptToken?
    public let operations: [CoreBluetoothPlannedOperation]
    public let snapshot: TelemetrySnapshot?
    public let semanticTelemetry: MobileTelemetrySnapshotDto?
    /// Admission evidence from this exact verified Rust notification step.
    public let captureNotificationEvidence: MobileCaptureNotificationEvidenceDto
    /// New vehicle-speed sample only, retaining Rust's original sample time.
    public let speedObservation: MobileRideMapSpeedObservationDto?
    public let actions: [SessionAction]
    public let captureContext: CoreBluetoothCaptureContext?

    public init(
        operations: [CoreBluetoothPlannedOperation],
        snapshot: TelemetrySnapshot?,
        semanticTelemetry: MobileTelemetrySnapshotDto? = nil,
        captureNotificationEvidence: MobileCaptureNotificationEvidenceDto = .unclassified,
        speedObservation: MobileRideMapSpeedObservationDto? = nil,
        actions: [SessionAction] = [],
        captureContext: CoreBluetoothCaptureContext? = nil,
        connectionAttempt: ConnectionAttemptToken? = nil
    ) {
        self.connectionAttempt = connectionAttempt
        self.operations = operations
        self.snapshot = snapshot
        self.semanticTelemetry = semanticTelemetry
        self.captureNotificationEvidence = captureNotificationEvidence
        self.speedObservation = speedObservation
        self.actions = actions
        self.captureContext = captureContext
    }
}

public enum CoreBluetoothWritePriority: Equatable, Sendable {
    case ordinary
    case drive
    case release
}

public protocol CoreBluetoothOperationSink: AnyObject {
    func subscribe(channel: BluetoothUuid)
    /// Reports admission synchronously and a final receipt when a queued write is submitted or rejected.
    /// Preserve priority through native queue admission. All receipts run on the transport's queue.
    func writeWithoutResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition
    func writeWithResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition
    func canSubmitWithoutResponse() -> Bool
    func disconnect()
    func peripheralIsReadyToSendWithoutResponse()
    func clearPendingWithoutResponseWrites()
}

/// Result of handing a write to the native Bluetooth transport.
public enum CoreBluetoothWriteDisposition: Equatable, Hashable, Sendable {
    /// CoreBluetooth accepted the write; this is not device acknowledgement.
    case submitted
    /// The host retained the write until CoreBluetooth can accept it.
    case queued
    /// The write could not be accepted by the transport.
    case rejected
    /// The native queue cancelled the write before it was submitted.
    case cancelled
}

extension CoreBluetoothOperationSink {
    public func writeWithoutResponse(channel: BluetoothUuid, bytes: Data) -> CoreBluetoothWriteDisposition {
        writeWithoutResponse(channel: channel, bytes: bytes, onReceipt: { _ in })
    }

    public func writeWithoutResponse(
        channel: BluetoothUuid, bytes: Data, onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        writeWithoutResponse(channel: channel, bytes: bytes, isCurrent: { true }, onReceipt: onReceipt)
    }

    public func writeWithoutResponse(
        channel: BluetoothUuid, bytes: Data, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        writeWithoutResponse(
            channel: channel, bytes: bytes, priority: .ordinary, isCurrent: isCurrent, onReceipt: onReceipt)
    }

    public func canSubmitWithoutResponse() -> Bool { true }
    public func peripheralIsReadyToSendWithoutResponse() {}
    public func clearPendingWithoutResponseWrites() {}

    public func writeWithResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        onReceipt(.rejected)
        return .rejected
    }
}

/// Queue-confined pending native writes, including their eventual transport receipts.
final class CoreBluetoothWriteQueue {
    private let capacity: Int
    private typealias PendingWrite = (
        isCurrent: () -> Bool, write: () -> Void, receipt: (CoreBluetoothWriteDisposition) -> Void,
        priority: CoreBluetoothWritePriority
    )
    private var pending: [PendingWrite] = []
    private var driveWasLastSubmitted = false

    init(capacity: Int) { self.capacity = capacity }

    func submit(
        canSend: () -> Bool,
        priority: CoreBluetoothWritePriority = .ordinary,
        isCurrent: @escaping () -> Bool = { true },
        write: @escaping () -> Void,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        discardExpired()
        guard isCurrent() else {
            onReceipt(.cancelled)
            return .cancelled
        }
        if pending.isEmpty, canSend() {
            write()
            noteSubmission(priority)
            onReceipt(.submitted)
            return .submitted
        }
        if pending.count >= capacity, priority != .ordinary {
            let displaced =
                pending.lastIndex(where: { $0.priority == .ordinary })
                ?? (priority == .release ? pending.lastIndex(where: { $0.priority == .drive }) : nil)
            if let displaced { pending.remove(at: displaced).receipt(.cancelled) }
        }
        guard pending.count < capacity else {
            onReceipt(.rejected)
            return .rejected
        }
        pending.append((isCurrent, write, onReceipt, priority))
        onReceipt(.queued)
        flush(canSend: canSend)
        return .queued
    }

    func flush(canSend: () -> Bool) {
        while !pending.isEmpty {
            discardExpired()
            guard !pending.isEmpty, canSend() else { return }
            let index: Int
            if let release = pending.firstIndex(where: { $0.priority == .release }) {
                index = release
            } else if driveWasLastSubmitted,
                let ordinary = pending.firstIndex(where: { $0.priority == .ordinary })
            {
                index = ordinary
            } else {
                index = pending.firstIndex(where: { $0.priority == .drive }) ?? 0
            }
            let next = pending.remove(at: index)
            guard next.isCurrent() else {
                next.receipt(.cancelled)
                continue
            }
            next.write()
            noteSubmission(next.priority)
            next.receipt(.submitted)
        }
    }

    private func discardExpired() {
        let previous = pending
        pending.removeAll(keepingCapacity: true)
        var expired: [PendingWrite] = []
        for item in previous {
            if item.isCurrent() { pending.append(item) } else { expired.append(item) }
        }
        expired.forEach { $0.receipt(.cancelled) }
    }

    private func noteSubmission(_ priority: CoreBluetoothWritePriority) {
        switch priority {
        case .drive: driveWasLastSubmitted = true
        case .ordinary: driveWasLastSubmitted = false
        case .release: break
        }
    }

    func clear() {
        let cancelled = pending
        pending.removeAll()
        driveWasLastSubmitted = false
        cancelled.forEach { $0.receipt(.cancelled) }
    }
}

public struct CoreBluetoothOperationExecutor {
    private weak var sink: CoreBluetoothOperationSink?

    public init(sink: CoreBluetoothOperationSink) {
        self.sink = sink
    }

    @discardableResult
    public func execute(
        _ operation: CoreBluetoothPlannedOperation,
        priority: CoreBluetoothWritePriority = .ordinary,
        isCurrent: @escaping () -> Bool,
        onWriteReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void = { _ in }
    ) -> CoreBluetoothWriteDisposition? {
        switch operation {
        case .subscribe(let channel):
            sink?.subscribe(channel: channel)
            return nil
        case .writeWithoutResponse(let channel, let bytes),
            .writeWithoutResponseWithOperationID(let channel, let bytes, _):
            guard let sink else {
                onWriteReceipt(.rejected)
                return .rejected
            }
            return sink.writeWithoutResponse(
                channel: channel, bytes: bytes, priority: priority, isCurrent: isCurrent, onReceipt: onWriteReceipt)
        case .writeWithResponse(let channel, let bytes),
            .writeWithResponseWithOperationID(let channel, let bytes, _):
            guard let sink else {
                onWriteReceipt(.rejected)
                return .rejected
            }
            return sink.writeWithResponse(
                channel: channel, bytes: bytes, priority: priority, isCurrent: isCurrent, onReceipt: onWriteReceipt)
        case .disconnect:
            sink?.disconnect()
            return nil
        }
    }
}

public struct CoreBluetoothPayloadByteCount: Equatable, Hashable, Sendable {
    public let rawValue: Int

    public init(_ rawValue: Int) {
        self.rawValue = Swift.max(0, rawValue)
    }
}

public enum CoreBluetoothLiveRecord: Equatable, Hashable, Sendable {
    case linkUp(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        writeLimit: TransportWriteLimitBytes
    )
    case gattInventory(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        inventory: CoreBluetoothGattInventory
    )
    case operation(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        operation: CoreBluetoothPlannedOperation
    )
    case writeReceipt(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        operation: CoreBluetoothPlannedOperation,
        disposition: CoreBluetoothWriteDisposition
    )
    case notification(
        channel: BluetoothUuid,
        byteCount: CoreBluetoothPayloadByteCount,
        at: MonotonicMilliseconds
    )
    case linkDown(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        at: MonotonicMilliseconds
    )
}

public struct CoreBluetoothCaptureContext: Equatable, Hashable, Sendable {
    public let platformIdentifier: CoreBluetoothPeripheralIdentifier
    public let advertisedServiceUuids: [BluetoothUuid]
    public let writeLimit: TransportWriteLimitBytes
    public let resolvedModelHint: CutoutModelHint

    public init(
        platformIdentifier: CoreBluetoothPeripheralIdentifier,
        advertisement: CoreBluetoothAdvertisement,
        writeLimit: TransportWriteLimitBytes
    ) {
        self.platformIdentifier = platformIdentifier
        self.advertisedServiceUuids = advertisement.advertisedServiceUuids
        self.writeLimit = writeLimit
        self.resolvedModelHint = advertisement.modelHint
    }
}

public struct CoreBluetoothScanPolicy: Equatable, Hashable, Sendable {
    public let serviceUuids: [BluetoothUuid]

    public init(serviceUuids: [BluetoothUuid]) {
        self.serviceUuids = serviceUuids
    }

    public static let aeroFalcon = CoreBluetoothScanPolicy(
        serviceUuids: mobileDiscoveryScanServiceUuids().compactMap { BluetoothUuid(Data($0.bytes)) }
    )
}

public enum CoreBluetoothCharacteristicProperty: Equatable, Hashable, Sendable {
    case read
    case write
    case writeWithoutResponse
    case notify
    case indicate
}

public struct CoreBluetoothGattCharacteristic: Equatable, Hashable, Sendable {
    public let uuid: BluetoothUuid
    public let properties: Set<CoreBluetoothCharacteristicProperty>

    public init(uuid: BluetoothUuid, properties: Set<CoreBluetoothCharacteristicProperty>) {
        self.uuid = uuid
        self.properties = properties
    }
}

public struct CoreBluetoothGattService: Equatable, Hashable, Sendable {
    public let uuid: BluetoothUuid
    public let characteristics: [CoreBluetoothGattCharacteristic]

    public init(uuid: BluetoothUuid, characteristics: [CoreBluetoothGattCharacteristic]) {
        self.uuid = uuid
        self.characteristics = characteristics
    }
}

public struct CoreBluetoothGattInventory: Equatable, Hashable, Sendable {
    public let services: [CoreBluetoothGattService]

    public init(services: [CoreBluetoothGattService]) {
        self.services = services
    }
}

public enum CoreBluetoothCentralAction: Equatable, Hashable, Sendable {
    case scan(serviceUuids: [BluetoothUuid])
    case connect(peripheralIdentifier: CoreBluetoothPeripheralIdentifier)
    case discoverServices([BluetoothUuid])
    case discoverCharacteristics(service: BluetoothUuid, characteristics: [BluetoothUuid])
}

public struct CoreBluetoothCentralCoordinator: Equatable, Hashable, Sendable {
    public let scanPolicy: CoreBluetoothScanPolicy
    public let writeLimit: TransportWriteLimitBytes

    public init(
        scanPolicy: CoreBluetoothScanPolicy = .aeroFalcon,
        writeLimit: TransportWriteLimitBytes
    ) {
        self.scanPolicy = scanPolicy
        self.writeLimit = writeLimit
    }

    public func startScanning() -> CoreBluetoothCentralAction {
        .scan(serviceUuids: scanPolicy.serviceUuids)
    }

    public func handleDiscovered(_ advertisement: CoreBluetoothAdvertisement) -> CoreBluetoothCentralAction? {
        guard scanPolicy.matches(advertisement) else {
            return nil
        }
        return .connect(peripheralIdentifier: advertisement.peripheralIdentifier)
    }

    public func discoverServices() -> CoreBluetoothCentralAction {
        .discoverServices(scanPolicy.serviceUuids)
    }

    public func discoverCharacteristics(in inventory: CoreBluetoothGattInventory) -> [CoreBluetoothCentralAction] {
        inventory.services
            .filter { scanPolicy.serviceUuids.contains($0.uuid) }
            .map { service in
                .discoverCharacteristics(
                    service: service.uuid,
                    characteristics: service.characteristics.map(\.uuid)
                )
            }
    }
}

extension CoreBluetoothScanPolicy {
    fileprivate func matches(_ advertisement: CoreBluetoothAdvertisement) -> Bool {
        !Set(serviceUuids).isDisjoint(with: advertisement.advertisedServiceUuids)
    }
}

#if canImport(CoreBluetooth)
    import CoreBluetooth

    extension CoreBluetoothScanPolicy {
        public var coreBluetoothServiceUuids: [CBUUID] {
            serviceUuids.map(\.coreBluetoothUuid)
        }
    }

    extension CoreBluetoothCentralAction {
        public var coreBluetoothServiceUuids: [CBUUID] {
            switch self {
            case .scan(let serviceUuids), .discoverServices(let serviceUuids):
                serviceUuids.map(\.coreBluetoothUuid)
            case .discoverCharacteristics(_, let characteristics):
                characteristics.map(\.coreBluetoothUuid)
            case .connect:
                []
            }
        }
    }

    extension BluetoothUuid {
        public var coreBluetoothUuid: CBUUID {
            if let shortUuid = bluetooth16Value {
                return CBUUID(string: String(format: "%04X", shortUuid))
            }
            return CBUUID(data: bytes)
        }

        public init?(coreBluetoothUuid: CBUUID) {
            switch coreBluetoothUuid.data.count {
            case 2:
                let value = coreBluetoothUuid.data.reduce(UInt16(0)) { ($0 << 8) | UInt16($1) }
                self = .bluetooth16(value)
            case 16:
                self.init(coreBluetoothUuid.data)
            default:
                return nil
            }
        }

        public var bluetooth16Value: UInt16? {
            let baseSuffix = Data([
                0x00, 0x00,
                0x10, 0x00,
                0x80, 0x00,
                0x00, 0x80,
                0x5f, 0x9b, 0x34, 0xfb,
            ])
            guard bytes.count == 16, bytes.prefix(2) == Data([0x00, 0x00]), bytes.suffix(12) == baseSuffix else {
                return nil
            }
            return (UInt16(bytes[2]) << 8) | UInt16(bytes[3])
        }
    }

    extension CoreBluetoothAdvertisement {
        public init(peripheral: CBPeripheral, advertisementData: [String: Any], rssi: NSNumber? = nil) {
            let localName = advertisementData[CBAdvertisementDataLocalNameKey] as? String
            let serviceUuids = (advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID] ?? []).compactMap(
                BluetoothUuid.init(coreBluetoothUuid:))
            let manufacturerData =
                (advertisementData[CBAdvertisementDataManufacturerDataKey] as? Data)
                .flatMap(CoreBluetoothManufacturerDataSummary.init(advertisementData:))
                .map { [$0] } ?? []
            self.init(
                peripheralIdentifier: CoreBluetoothPeripheralIdentifier(peripheral.identifier.uuidString),
                localName: localName ?? peripheral.name,
                advertisedServiceUuids: serviceUuids,
                manufacturerData: manufacturerData,
                rssiDbm: rssi.map(Int16.init(truncating:))
            )
        }

        public init(discoveryObservation observation: DiscoveryObservationSnapshot) {
            self.init(
                peripheralIdentifier: CoreBluetoothPeripheralIdentifier(observation.platformIdentifier),
                localName: observation.advertisedNameText,
                advertisedServiceUuids: observation.advertisedServiceUuids.compactMap {
                    BluetoothUuid($0.bytes)
                },
                manufacturerData: observation.manufacturerData.map(CoreBluetoothManufacturerDataSummary.init),
                rssiDbm: observation.rssiDbm
            )
        }
    }

    extension DiscoveryObservation {
        public init(_ advertisement: CoreBluetoothAdvertisement) {
            self.init(
                platformIdentifier: advertisement.peripheralIdentifier.rawValue,
                advertisedName: advertisement.localName.map { Data($0.utf8) },
                advertisedServiceUuids: advertisement.advertisedServiceUuids.map(DiscoveryServiceUuid.init),
                manufacturerData: advertisement.manufacturerData.map(DiscoveryManufacturerDataSummary.init),
                rssiDbm: advertisement.rssiDbm
            )
        }
    }

    extension CoreBluetoothManufacturerDataSummary {
        public init(_ summary: DiscoveryManufacturerDataSummary) {
            self.init(companyIdentifier: summary.companyIdentifier, payloadLength: summary.payloadLen)
        }
    }

    extension DiscoveryManufacturerDataSummary {
        public init(_ summary: CoreBluetoothManufacturerDataSummary) {
            self.init(companyIdentifier: summary.companyIdentifier, payloadLen: summary.payloadLength)
        }
    }

    extension CoreBluetoothManufacturerDataSummary {
        fileprivate init?(advertisementData: Data) {
            if advertisementData.count >= 2 {
                let companyIdentifier = UInt16(advertisementData[0]) | (UInt16(advertisementData[1]) << 8)
                self.init(
                    companyIdentifier: companyIdentifier,
                    payloadLength: UInt64(advertisementData.count.saturatingSubtracting(2))
                )
            } else {
                return nil
            }
        }
    }

    extension Int {
        fileprivate func saturatingSubtracting(_ rhs: Int) -> Int {
            Swift.max(0, self - rhs)
        }
    }

    extension CoreBluetoothCharacteristicProperty {
        public init?(coreBluetoothProperty: CBCharacteristicProperties) {
            switch coreBluetoothProperty {
            case .read:
                self = .read
            case .write:
                self = .write
            case .writeWithoutResponse:
                self = .writeWithoutResponse
            case .notify:
                self = .notify
            case .indicate:
                self = .indicate
            default:
                return nil
            }
        }
    }

    extension CoreBluetoothGattCharacteristic {
        public init?(characteristic: CBCharacteristic) {
            guard let uuid = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) else {
                return nil
            }
            let candidateProperties: [CoreBluetoothCharacteristicProperty] = [
                .read,
                .write,
                .writeWithoutResponse,
                .notify,
                .indicate,
            ]
            let properties = Set(
                candidateProperties.filter {
                    characteristic.properties.contains($0.coreBluetoothProperty)
                })
            self.init(uuid: uuid, properties: properties)
        }
    }

    extension CoreBluetoothGattService {
        public init?(service: CBService) {
            guard let uuid = BluetoothUuid(coreBluetoothUuid: service.uuid) else {
                return nil
            }
            self.init(
                uuid: uuid,
                characteristics: (service.characteristics ?? []).compactMap(CoreBluetoothGattCharacteristic.init)
            )
        }
    }

    extension CoreBluetoothGattInventory {
        public init(services: [CBService]) {
            self.init(services: services.compactMap(CoreBluetoothGattService.init))
        }
    }

    extension CBPeripheral {
        fileprivate var withoutResponseWriteLimit: UInt16 {
            UInt16(clamping: maximumWriteValueLength(for: .withoutResponse))
        }
    }

    extension CoreBluetoothCharacteristicProperty {
        fileprivate var coreBluetoothProperty: CBCharacteristicProperties {
            switch self {
            case .read:
                .read
            case .write:
                .write
            case .writeWithoutResponse:
                .writeWithoutResponse
            case .notify:
                .notify
            case .indicate:
                .indicate
            }
        }
    }

    public final class CoreBluetoothPeripheralOperationSink: CoreBluetoothOperationSink {
        private let peripheral: CBPeripheral
        private let pendingWithoutResponseWrites = CoreBluetoothWriteQueue(capacity: 64)

        public init(peripheral: CBPeripheral) {
            self.peripheral = peripheral
        }

        public func subscribe(channel: BluetoothUuid) {
            guard let characteristic = peripheral.characteristic(for: channel) else {
                return
            }
            peripheral.setNotifyValue(true, for: characteristic)
        }

        public func writeWithoutResponse(
            channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
            onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
        ) -> CoreBluetoothWriteDisposition {
            submitWrite(
                channel: channel, bytes: bytes, writeType: .withoutResponse,
                priority: priority, isCurrent: isCurrent, onReceipt: onReceipt
            )
        }

        public func writeWithResponse(
            channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
            onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
        ) -> CoreBluetoothWriteDisposition {
            submitWrite(
                channel: channel, bytes: bytes, writeType: .withResponse,
                priority: priority, isCurrent: isCurrent, onReceipt: onReceipt
            )
        }

        private func submitWrite(
            channel: BluetoothUuid, bytes: Data, writeType: CBCharacteristicWriteType,
            priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
            onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
        ) -> CoreBluetoothWriteDisposition {
            guard let characteristic = peripheral.characteristic(for: channel) else {
                onReceipt(.rejected)
                return .rejected
            }
            let requiredProperty: CBCharacteristicProperties =
                writeType == .withResponse ? .write : .writeWithoutResponse
            guard characteristic.properties.contains(requiredProperty) else {
                onReceipt(.rejected)
                return .rejected
            }
            if writeType == .withResponse {
                guard isCurrent() else {
                    onReceipt(.cancelled)
                    return .cancelled
                }
                peripheral.writeValue(bytes, for: characteristic, type: .withResponse)
                onReceipt(.submitted)
                return .submitted
            }
            return pendingWithoutResponseWrites.submit(
                canSend: { peripheral.canSendWriteWithoutResponse },
                priority: priority,
                isCurrent: isCurrent,
                write: { [peripheral] in
                    peripheral.writeValue(bytes, for: characteristic, type: .withoutResponse)
                },
                onReceipt: onReceipt
            )
        }

        public func canSubmitWithoutResponse() -> Bool {
            peripheral.canSendWriteWithoutResponse
        }

        public func peripheralIsReadyToSendWithoutResponse() {
            pendingWithoutResponseWrites.flush { peripheral.canSendWriteWithoutResponse }
        }

        public func clearPendingWithoutResponseWrites() {
            pendingWithoutResponseWrites.clear()
        }

        public func disconnect() {
            // Disconnect is owned by CBCentralManager; this sink only owns peripheral operations.
        }
    }

    extension CBPeripheral {
        fileprivate func characteristic(for channel: BluetoothUuid) -> CBCharacteristic? {
            let uuid = channel.coreBluetoothUuid
            return services?
                .lazy
                .compactMap { $0.characteristics }
                .joined()
                .first { $0.uuid == uuid }
        }
    }
#endif
