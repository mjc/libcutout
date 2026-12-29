import CutoutMobileFFI
import Foundation

private func localizedLiveActivityText(_ key: String, _ arguments: CVarArg...) -> String {
    String(
        format: Bundle.module.localizedString(forKey: key, value: nil, table: "Localizable"),
        locale: .current,
        arguments: arguments
    )
}

public enum LiveActivityRideIdentitySource: String, Codable, Equatable, Hashable, Sendable {
    case productionModel
    case productionDevice
    case unavailable

    fileprivate var mobileDto: MobileLiveActivityIdentitySourceDto {
        switch self {
        case .productionModel: .productionModel
        case .productionDevice: .productionDevice
        case .unavailable: .unavailable
        }
    }
}

public struct LiveActivityRideIdentity: Codable, Equatable, Hashable, Sendable {
    public let label: String
    public let source: LiveActivityRideIdentitySource

    public init(label: String, source: LiveActivityRideIdentitySource) {
        self.label = label
        self.source = source
    }

    public static func model(_ model: ElectricUnicycleModel) -> Self {
        Self(label: model.displayName, source: .productionModel)
    }

    public static func device(_ label: String) -> Self {
        Self(label: label, source: .productionDevice)
    }

    public static var unavailable: Self {
        Self(label: localizedLiveActivityText("live_activity.identity.unavailable"), source: .unavailable)
    }

    public static var accessibilityLabel: String {
        localizedLiveActivityText("live_activity.accessibility.device")
    }

    public func accessibilityValue(for connectionState: LiveActivityRideConnectionState) -> String {
        let spokenIdentity = source == .unavailable ? Self.accessibilityLabel : label
        return localizedLiveActivityText(
            "live_activity.accessibility.identity_connection",
            spokenIdentity,
            connectionState.accessibilityValue
        )
    }
}

public enum LiveActivityRideConnectionState: String, Codable, Equatable, Hashable, Sendable {
    case connected
    case disconnected
    case stale
    case waitingForFirstTelemetry
    case unavailable

    fileprivate init(_ dto: MobileLiveActivityConnectionStateDto) {
        self =
            switch dto {
            case .connected: .connected
            case .disconnected: .disconnected
            case .stale: .stale
            case .waitingForFirstTelemetry: .waitingForFirstTelemetry
            case .unavailable: .unavailable
            }
    }

    fileprivate var mobileDto: MobileLiveActivityConnectionStateDto {
        switch self {
        case .connected: .connected
        case .disconnected: .disconnected
        case .stale: .stale
        case .waitingForFirstTelemetry: .waitingForFirstTelemetry
        case .unavailable: .unavailable
        }
    }

    public var accessibilityValue: String {
        switch self {
        case .connected:
            localizedLiveActivityText("live_activity.connection.connected")
        case .disconnected:
            localizedLiveActivityText("live_activity.connection.disconnected")
        case .stale:
            localizedLiveActivityText("live_activity.connection.stale")
        case .waitingForFirstTelemetry:
            localizedLiveActivityText("live_activity.connection.waiting_for_telemetry")
        case .unavailable:
            localizedLiveActivityText("live_activity.connection.unavailable")
        }
    }
}

public enum LiveActivityRideGlyph: String, Codable, Equatable, Hashable, Sendable {
    case electricUnicycle
    case floatwheelAtom
    case onewheel
    case scooter
    case eskate
    case ebike
    case emoto
    case unknown

    public init(vehicleKind: VehicleKind) {
        self =
            switch vehicleKind {
            case .electricUnicycle: .electricUnicycle
            case .onewheel: .onewheel
            case .scooter: .scooter
            case .eskate: .eskate
            case .ebike: .ebike
            case .emoto: .emoto
            case .unknown: .unknown
            }
    }
}

public enum LiveActivityRideValueState: String, Codable, Equatable, Hashable, Sendable {
    case available
    case unavailable
    case stale
    case notApplicable
    case deferred

    fileprivate init(_ dto: MobileLiveActivityValueStateDto) {
        self =
            switch dto {
            case .available: .available
            case .unavailable: .unavailable
            case .stale: .stale
            case .notApplicable: .notApplicable
            case .deferred: .deferred
            }
    }

    fileprivate var mobileDto: MobileLiveActivityValueStateDto {
        switch self {
        case .available: .available
        case .unavailable: .unavailable
        case .stale: .stale
        case .notApplicable: .notApplicable
        case .deferred: .deferred
        }
    }
}

public enum LiveActivityRideValueSource: String, Codable, Equatable, Hashable, Sendable {
    case sessionState
    case liveTelemetry
    case derivedTelemetry
    case appLifecycle
    case explicitlyUnavailable
    case notApplicable
    case deferred

    fileprivate init(_ dto: MobileLiveActivityValueSourceDto) {
        self =
            switch dto {
            case .sessionState: .sessionState
            case .liveTelemetry: .liveTelemetry
            case .derivedTelemetry: .derivedTelemetry
            case .appLifecycle: .appLifecycle
            case .explicitlyUnavailable: .explicitlyUnavailable
            case .notApplicable: .notApplicable
            case .deferred: .deferred
            }
    }

    fileprivate var mobileDto: MobileLiveActivityValueSourceDto {
        switch self {
        case .sessionState: .sessionState
        case .liveTelemetry: .liveTelemetry
        case .derivedTelemetry: .derivedTelemetry
        case .appLifecycle: .appLifecycle
        case .explicitlyUnavailable: .explicitlyUnavailable
        case .notApplicable: .notApplicable
        case .deferred: .deferred
        }
    }
}

public struct LiveActivityRideValue: Codable, Equatable, Hashable, Sendable {
    public let label: String
    public let value: String
    public let unit: String?
    public let normalizedProgress: Double?
    public let accessibilityDetail: String?
    public let state: LiveActivityRideValueState
    public let source: LiveActivityRideValueSource

    public init(
        label: String,
        value: String,
        unit: String?,
        normalizedProgress: Double? = nil,
        accessibilityDetail: String? = nil,
        state: LiveActivityRideValueState,
        source: LiveActivityRideValueSource
    ) {
        self.label = label
        self.value = value
        self.unit = unit
        self.normalizedProgress = normalizedProgress
        self.accessibilityDetail = accessibilityDetail
        self.state = state
        self.source = source
    }

    public static func available(
        label: String,
        value: String,
        unit: String?,
        normalizedProgress: Double? = nil,
        accessibilityDetail: String? = nil,
        source: LiveActivityRideValueSource
    ) -> Self {
        Self(
            label: label,
            value: value,
            unit: unit,
            normalizedProgress: normalizedProgress,
            accessibilityDetail: accessibilityDetail,
            state: .available,
            source: source
        )
    }

    public static func unavailable(
        label: String,
        unit: String? = nil,
        accessibilityDetail: String? = nil
    ) -> Self {
        Self(
            label: label,
            value: "--",
            unit: unit,
            accessibilityDetail: accessibilityDetail,
            state: .unavailable,
            source: .explicitlyUnavailable
        )
    }

    public static func stale(
        label: String,
        value: String,
        unit: String?,
        normalizedProgress: Double? = nil,
        accessibilityDetail: String? = nil,
        source: LiveActivityRideValueSource
    ) -> Self {
        Self(
            label: label,
            value: value,
            unit: unit,
            normalizedProgress: normalizedProgress,
            accessibilityDetail: accessibilityDetail,
            state: .stale,
            source: source
        )
    }

    public static func notApplicable(label: String, unit: String? = nil) -> Self {
        Self(
            label: label,
            value: localizedLiveActivityText("live_activity.value.not_applicable"),
            unit: unit,
            state: .notApplicable,
            source: .notApplicable
        )
    }

    public static func deferred(label: String, unit: String? = nil) -> Self {
        Self(label: label, value: "--", unit: unit, state: .deferred, source: .deferred)
    }

    public var progressValue: Double? {
        mobileLiveActivityProgress(
            kind: .percent,
            unit: unit,
            state: state.mobileDto,
            normalizedProgress: normalizedProgress
        )
    }

    public var displayValue: String {
        switch state {
        case .available, .stale:
            value
        case .notApplicable:
            localizedLiveActivityText("live_activity.value.not_applicable_compact")
        case .unavailable, .deferred:
            "--"
        }
    }

    public var accessibilityText: String {
        [value, unit, accessibilityDetail]
            .compactMap { $0 }
            .filter { !$0.isEmpty }
            .joined(separator: ", ")
    }

    public var accessibilityProvenance: String? {
        switch source {
        case .liveTelemetry:
            localizedLiveActivityText("live_activity.provenance.vehicle_telemetry")
        case .derivedTelemetry:
            localizedLiveActivityText("live_activity.provenance.derived_telemetry")
        case .sessionState:
            localizedLiveActivityText("live_activity.provenance.session_state")
        case .appLifecycle:
            localizedLiveActivityText("live_activity.provenance.app_state")
        case .explicitlyUnavailable, .notApplicable, .deferred:
            nil
        }
    }

    public var accessibilityValue: String {
        switch state {
        case .available:
            [value, unit, accessibilityProvenance, accessibilityDetail].compactMap { $0 }.joined(separator: ", ")
        case .stale:
            [
                value, unit, accessibilityProvenance, accessibilityDetail,
                localizedLiveActivityText("live_activity.connection.stale"),
            ].compactMap { $0 }.joined(separator: ", ")
        case .unavailable:
            [localizedLiveActivityText("live_activity.connection.unavailable"), unit, accessibilityDetail].compactMap {
                $0
            }.joined(separator: ", ")
        case .notApplicable:
            [localizedLiveActivityText("live_activity.value.not_applicable_accessibility"), unit].compactMap { $0 }
                .joined(separator: ", ")
        case .deferred:
            [localizedLiveActivityText("live_activity.value.waiting_for_data"), unit, accessibilityDetail].compactMap {
                $0
            }.joined(separator: ", ")
        }
    }

    public var speedGaugeProgressValue: Double? {
        mobileLiveActivityProgress(
            kind: .speed,
            unit: unit,
            state: state.mobileDto,
            normalizedProgress: normalizedProgress
        )
    }
}

public enum LiveActivityRideHeadroomSeverity: String, Codable, Equatable, Hashable, Sendable {
    case nominal
    case reduceAcceleration
    case unavailable
    case notApplicable

    fileprivate init(_ dto: MobileLiveActivityHeadroomSeverityDto) {
        self =
            switch dto {
            case .nominal: .nominal
            case .reduceAcceleration: .reduceAcceleration
            case .unavailable: .unavailable
            case .notApplicable: .notApplicable
            }
    }

    fileprivate var mobileDto: MobileLiveActivityHeadroomSeverityDto {
        switch self {
        case .nominal: .nominal
        case .reduceAcceleration: .reduceAcceleration
        case .unavailable: .unavailable
        case .notApplicable: .notApplicable
        }
    }
}

public enum LiveActivityRidePwmSeverity: String, Codable, Equatable, Hashable, Sendable {
    case nominal
    case critical
    case unavailable

    public static var criticalThreshold: Double {
        Double(liveActivityPwmCriticalPermille()) / 1_000
    }

    public init(pwm: LiveActivityRideValue) {
        self =
            switch mobileLiveActivityPwmSeverity(progress: pwm.progressValue) {
            case .nominal: .nominal
            case .critical: .critical
            case .unavailable: .unavailable
            }
    }

    public var accessibilityDescription: String? {
        self == .critical ? localizedLiveActivityText("live_activity.pwm.critical") : nil
    }
}

public enum PevLiveActivityMetricRole: CaseIterable, Hashable, Sendable {
    case battery
    case packVoltage
    case pwm
    case mode
    case duration
    case distance
    case chargeEstimate
    case headroom
    case temperature

    fileprivate init(_ dto: MobileLiveActivityMetricRoleDto) {
        self =
            switch dto {
            case .battery: .battery
            case .packVoltage: .packVoltage
            case .pwm: .pwm
            case .mode: .mode
            case .duration: .duration
            case .distance: .distance
            case .chargeEstimate: .chargeEstimate
            case .headroom: .headroom
            case .temperature: .temperature
            }
    }

    fileprivate var mobileDto: MobileLiveActivityMetricRoleDto {
        switch self {
        case .battery: .battery
        case .packVoltage: .packVoltage
        case .pwm: .pwm
        case .mode: .mode
        case .duration: .duration
        case .distance: .distance
        case .chargeEstimate: .chargeEstimate
        case .headroom: .headroom
        case .temperature: .temperature
        }
    }

    public var isRepeatedInSafetyFooter: Bool {
        mobileLiveActivityMetricIsRepeatedInSafetyFooter(role: mobileDto)
    }

    public func accessibilitySortPriority(for severity: LiveActivityRideHeadroomSeverity?) -> Double {
        mobileLiveActivityMetricAccessibilityPriority(
            role: mobileDto,
            headroomSeverity: severity?.mobileDto
        )
    }
}

public struct LiveActivityRideGridMetric: Equatable, Sendable {
    public let role: PevLiveActivityMetricRole
    public let value: LiveActivityRideValue
}

private enum LiveActivityBalanceInstrumentKind: String, Codable, Sendable {
    case electricUnicycle
    case refloat
    case unavailable

    init(_ dto: MobileLiveActivityInstrumentDto) {
        self =
            switch dto {
            case .electricUnicycle: .electricUnicycle
            case .refloat: .refloat
            case .unavailable: .unavailable
            }
    }

    var mobileDto: MobileLiveActivityInstrumentDto {
        switch self {
        case .electricUnicycle: .electricUnicycle
        case .refloat: .refloat
        case .unavailable: .unavailable
        }
    }
}

public struct LiveActivityRideSnapshot: Codable, Equatable, Hashable, Sendable {
    public let identity: LiveActivityRideIdentity
    public let glyph: LiveActivityRideGlyph
    public let connectionState: LiveActivityRideConnectionState
    public let sessionStatus: LiveActivityRideValue
    public let speed: LiveActivityRideValue
    public let battery: LiveActivityRideValue
    public let packVoltage: LiveActivityRideValue
    public let pwm: LiveActivityRideValue
    public let mode: LiveActivityRideValue
    public let duration: LiveActivityRideValue
    public let distance: LiveActivityRideValue
    private let storedHeadroom: LiveActivityRideValue
    private let storedHeadroomSeverity: LiveActivityRideHeadroomSeverity?
    public let beeps: LiveActivityRideValue
    public let temperature: LiveActivityRideValue
    public let chargeEstimate: LiveActivityRideValue
    // Persist only the rendering choice derived from Rust identity. Older device
    // snapshots lack this evidence, so every presentation route fails closed.
    private var balanceInstrumentKind: LiveActivityBalanceInstrumentKind?

    private enum CodingKeys: String, CodingKey {
        case identity, glyph, connectionState, sessionStatus, speed, battery, packVoltage, pwm
        case mode, duration, distance, beeps, temperature, chargeEstimate, balanceInstrumentKind
        case storedHeadroom = "headroom"
        case storedHeadroomSeverity = "headroomSeverity"
    }

    private var presentation: MobileLiveActivityPresentationDto {
        mobileLiveActivityPresentation(
            input: MobileLiveActivityPresentationInputDto(
                identitySource: identity.source.mobileDto,
                instrument: balanceInstrumentKind?.mobileDto,
                storedHeadroomSeverity: storedHeadroomSeverity?.mobileDto,
                hasPwmProgress: pwm.progressValue != nil,
                modeState: mode.state.mobileDto,
                durationState: duration.state.mobileDto,
                distanceState: distance.state.mobileDto,
                chargeEstimateState: chargeEstimate.state.mobileDto
            )
        )
    }

    public var headroom: LiveActivityRideValue {
        presentation.usesBalanceInstruments
            ? storedHeadroom : .notApplicable(label: localizedLiveActivityText("live_activity.label.headroom"))
    }

    public var headroomSeverity: LiveActivityRideHeadroomSeverity? {
        presentation.effectiveHeadroomSeverity.map(LiveActivityRideHeadroomSeverity.init)
    }

    public init(
        identity: LiveActivityRideIdentity,
        glyph: LiveActivityRideGlyph = .electricUnicycle,
        deviceIdentity: MobileDeviceIdentityDto? = nil,
        rideState: EucRideScreenState,
        now: MonotonicMilliseconds? = nil,
        staleAfter staleThreshold: MonotonicMilliseconds = RideTelemetryFreshnessPolicy.staleAfter,
        rideDuration: MonotonicMilliseconds? = nil,
        rideDistance: Distance? = nil,
        useMetricUnits: Bool = false
    ) {
        let projection = mobileProjectLiveActivitySnapshot(
            input: MobileLiveActivityInputDto(
                identitySource: identity.source.mobileDto,
                displayKind: deviceIdentity?.rideVehicle.displayKind,
                linkStage: rideState.phase.mobileLiveActivityLinkStage,
                hasVisibleTelemetry: rideState.telemetryAvailability == .populated,
                updatedAtMs: (rideState.telemetry?.at ?? rideState.displayState.lastUpdate)?.rawValue,
                nowMs: now?.rawValue,
                staleAfterMs: staleThreshold.rawValue,
                rawSpeedMmPerS: rideState.displayState.speed.millimetersPerSecond,
                batteryReportedPercent: rideState.telemetry?.batteryLevelReported?.value,
                batteryEstimatedPercent: rideState.telemetry?.batteryLevelEstimated?.value,
                voltageMillivolts: rideState.telemetry?.voltage?.value,
                pwmHeadroomApplicability: rideState.pwmHeadroomApplicability.mobileLiveActivityDto,
                pwmPermille: rideState.telemetry?.pwm?.permille,
                hasPwmHeadroom: rideState.pwmHeadroomPermille != nil,
                reduceAcceleration: rideState.warningSeverity == .reduceAcceleration,
                controllerTemperatureMillicelsius: rideState.telemetry?.controllerTemperature?.value,
                motorTemperatureMillicelsius: rideState.telemetry?.motorTemperature?.value,
                batteryTemperatureMillicelsius: rideState.telemetry?.batteryTemperature?.value,
                rideDurationMs: rideDuration?.rawValue,
                rideDistanceMm: rideDistance?.value,
                chargePhase: rideState.chargeEstimate.kind.mobileLiveActivityChargePhase
            )
        )

        self.identity = identity
        self.glyph = glyph
        self.connectionState = LiveActivityRideConnectionState(projection.connectionState)
        self.sessionStatus = Self.value(
            from: projection.sessionStatus,
            label: localizedLiveActivityText("live_activity.label.status"),
            value: rideState.statusText
        )

        let speedUnit = RideUnits.speedUnit(useMetricUnits: useMetricUnits)
        self.speed = Self.value(
            from: projection.speed.slot,
            label: localizedLiveActivityText("live_activity.label.speed"),
            value: projection.speed.displayMmPerS.map {
                RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetricUnits)
            },
            unit: speedUnit,
            normalizedProgress: projection.speed.displayMmPerS.map {
                RideUnits.speedValue(millimetersPerSecond: $0) / 50
            }
        )

        self.battery = Self.value(
            from: projection.battery.slot,
            label: localizedLiveActivityText("live_activity.label.battery"),
            value: projection.battery.percent.map { Self.percentageString(fromPercent: $0) },
            unit: RideUnits.percentUnit,
            normalizedProgress: projection.battery.percent.map { Double($0) / 100 }
        )

        self.packVoltage = Self.value(
            from: projection.packVoltage.slot,
            label: localizedLiveActivityText("live_activity.label.voltage"),
            value: projection.packVoltage.millivolts.map {
                Self.decimalString(fromMillivolts: $0, fractionDigits: 1)
            },
            unit: RideUnits.voltageUnit
        )

        self.pwm = Self.value(
            from: projection.pwm.slot,
            label: localizedLiveActivityText("live_activity.label.pwm"),
            value: projection.pwm.magnitudePermille.map { Self.percentageString(fromPermille: $0) },
            unit: RideUnits.percentUnit,
            normalizedProgress: projection.pwm.magnitudePermille.map { Double($0) / 1_000 }
        )

        self.mode = Self.value(
            from: projection.mode,
            label: localizedLiveActivityText("live_activity.label.mode")
        )

        self.duration = Self.value(
            from: projection.duration.slot,
            label: localizedLiveActivityText("live_activity.label.duration"),
            value: projection.duration.milliseconds.map { Self.durationString(from: MonotonicMilliseconds($0)) }
        )

        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        self.distance = Self.value(
            from: projection.distance.slot,
            label: localizedLiveActivityText("live_activity.label.distance"),
            value: projection.distance.millimeters.map {
                RideUnits.distanceText(millimeters: $0, useMetricUnits: useMetricUnits)
            },
            unit: distanceUnit
        )

        self.balanceInstrumentKind = LiveActivityBalanceInstrumentKind(projection.instrument)
        self.storedHeadroom = Self.value(
            from: projection.headroom.slot,
            label: localizedLiveActivityText("live_activity.label.headroom"),
            value: projection.headroom.reduceAcceleration
                ? localizedLiveActivityText("live_activity.headroom.reduce_acceleration")
                : localizedLiveActivityText("live_activity.headroom.good")
        )
        self.storedHeadroomSeverity = LiveActivityRideHeadroomSeverity(projection.headroom.severity)

        self.beeps = Self.value(
            from: projection.beeps,
            label: localizedLiveActivityText("live_activity.label.beeps")
        )

        self.temperature = Self.value(
            from: projection.temperature.slot,
            label: localizedLiveActivityText("live_activity.label.temperature"),
            value: projection.temperature.millicelsius.map {
                Self.decimalString(fromMillicelsius: $0, fractionDigits: 0)
            },
            unit: Self.temperatureUnit()
        )

        let estimate = rideState.chargeEstimate
        self.chargeEstimate = Self.value(
            from: projection.chargeEstimate,
            label: localizedLiveActivityText("live_activity.label.charge"),
            value: estimate.displayValue,
            accessibilityDetail: estimate.displayDetail
        )
    }

    public init(
        identity: LiveActivityRideIdentity,
        glyph: LiveActivityRideGlyph = .electricUnicycle,
        connectionState: LiveActivityRideConnectionState,
        sessionStatus: LiveActivityRideValue,
        speed: LiveActivityRideValue,
        battery: LiveActivityRideValue,
        packVoltage: LiveActivityRideValue,
        pwm: LiveActivityRideValue,
        mode: LiveActivityRideValue,
        duration: LiveActivityRideValue,
        distance: LiveActivityRideValue,
        headroom: LiveActivityRideValue,
        beeps: LiveActivityRideValue,
        temperature: LiveActivityRideValue,
        chargeEstimate: LiveActivityRideValue? = nil,
        headroomSeverity: LiveActivityRideHeadroomSeverity? = nil
    ) {
        self.identity = identity
        self.glyph = glyph
        self.connectionState = connectionState
        self.sessionStatus = sessionStatus
        self.speed = speed
        self.battery = battery
        self.packVoltage = packVoltage
        self.pwm = pwm
        self.mode = mode
        self.duration = duration
        self.distance = distance
        self.storedHeadroom = headroom
        self.storedHeadroomSeverity = headroomSeverity
        self.balanceInstrumentKind = nil
        self.beeps = beeps
        self.temperature = temperature
        self.chargeEstimate =
            chargeEstimate ?? .deferred(label: localizedLiveActivityText("live_activity.label.charge"))
    }

    public var visibleValues: [LiveActivityRideValue] {
        [
            speed,
            battery,
            packVoltage,
            pwm,
            mode,
            duration,
            distance,
            headroom,
            beeps,
            temperature,
            chargeEstimate,
        ]
    }

    /// Visual and spoken grid content share the same stable metric ownership.
    /// The safety footer owns headroom, beep state and temperature.
    public var metricGridValues: [LiveActivityRideGridMetric] {
        presentation.metricGridRoles.map { roleDto in
            let role = PevLiveActivityMetricRole(roleDto)
            let value: LiveActivityRideValue =
                switch role {
                case .battery: battery
                case .packVoltage: packVoltage
                case .pwm: pwm
                case .mode: mode
                case .duration: duration
                case .distance: distance
                case .chargeEstimate: chargeEstimate
                case .headroom: headroom
                case .temperature: temperature
                }
            return LiveActivityRideGridMetric(role: role, value: value)
        }
    }

    public var compactTrailingValue: LiveActivityRideValue {
        PevLiveActivityMetricRole(presentation.compactTrailingRole) == .headroom ? headroom : battery
    }

    public var showsSecondarySafetyMetrics: Bool {
        presentation.showsSecondarySafetyMetrics
    }

    public var pwmSeverity: LiveActivityRidePwmSeverity {
        LiveActivityRidePwmSeverity(pwm: pwm)
    }

    public var showsCompactPwmBar: Bool {
        presentation.showsCompactPwmBar
    }

    public static var activityAccessibilityLabel: String {
        localizedLiveActivityText("live_activity.accessibility.ride")
    }

    public var minimalAccessibilitySummary: String {
        var parts = [
            identity.accessibilityValue(for: connectionState),
            localizedLiveActivityText(
                "live_activity.accessibility.labeled_value",
                speed.label,
                speed.accessibilityValue
            ),
        ]
        if presentation.includesHeadroomInMinimalSummary {
            parts.append(
                localizedLiveActivityText(
                    "live_activity.accessibility.labeled_value",
                    headroom.label,
                    headroom.accessibilityValue
                )
            )
        }
        return parts.joined(separator: ", ")
    }

    public func presented(isStale: Bool) -> Self {
        guard
            let nextConnection = mobileLiveActivityStaleOverrideState(
                connectionState: connectionState.mobileDto,
                isStale: isStale
            )
        else { return self }

        var stale = Self(
            identity: identity,
            glyph: glyph,
            connectionState: LiveActivityRideConnectionState(nextConnection),
            sessionStatus: sessionStatus.stalePresentation,
            speed: speed.stalePresentation,
            battery: battery.stalePresentation,
            packVoltage: packVoltage.stalePresentation,
            pwm: pwm.stalePresentation,
            mode: mode.stalePresentation,
            duration: duration.stalePresentation,
            distance: distance.stalePresentation,
            headroom: headroom.stalePresentation,
            beeps: beeps.stalePresentation,
            temperature: temperature.stalePresentation,
            chargeEstimate: chargeEstimate.stalePresentation,
            headroomSeverity: headroomSeverity
        )
        stale.balanceInstrumentKind = balanceInstrumentKind
        return stale
    }
}

extension LiveActivityRideValue {
    fileprivate var stalePresentation: Self {
        let nextState = LiveActivityRideValueState(
            mobileLiveActivityStaleValueState(state: state.mobileDto)
        )
        guard nextState != state else { return self }
        return Self(
            label: label,
            value: value,
            unit: unit,
            normalizedProgress: normalizedProgress,
            accessibilityDetail: accessibilityDetail,
            state: nextState,
            source: source
        )
    }
}

extension SessionConnectionPhase {
    fileprivate var mobileLiveActivityLinkStage: MobileLinkStageDto {
        switch self {
        case .starting: .starting
        case .scanning: .scanning
        case .bluetoothPermissionDenied: .permissionDenied
        case .bluetoothUnavailable: .unavailable
        case .connecting: .connecting
        case .discoveringServices: .discovering
        case .subscribing: .subscribing
        case .live: .live
        case .failed: .failed
        }
    }
}

extension EucRideMetricApplicability {
    fileprivate var mobileLiveActivityDto: MobileLiveActivityMetricApplicabilityDto {
        switch self {
        case .available: .available
        case .unavailable: .unavailable
        case .notApplicable: .notApplicable
        }
    }
}

extension ChargeEstimateStateKind {
    fileprivate var mobileLiveActivityChargePhase: MobileLiveActivityChargePhaseDto {
        switch self {
        case .full: .full
        case .balancing: .balancing
        case .collectingSamples: .collectingSamples
        case .available: .available
        case .unavailable: .unavailable
        case .stale: .stale
        case .failed: .failed
        }
    }
}

extension LiveActivityRideSnapshot {
    static func deriveConnectionState(
        identity _: LiveActivityRideIdentity,
        rideState: EucRideScreenState,
        now: MonotonicMilliseconds?,
        staleAfter staleThreshold: MonotonicMilliseconds
    ) -> LiveActivityRideConnectionState {
        LiveActivityRideConnectionState(
            mobileLiveActivityConnectionState(
                stage: rideState.phase.mobileLiveActivityLinkStage,
                hasVisibleTelemetry: rideState.telemetryAvailability == .populated,
                updatedAtMs: (rideState.telemetry?.at ?? rideState.displayState.lastUpdate)?.rawValue,
                nowMs: now?.rawValue,
                staleAfterMs: staleThreshold.rawValue
            )
        )
    }

    static func chargeEstimateValue(
        rideState: EucRideScreenState,
        connectionState: LiveActivityRideConnectionState
    ) -> LiveActivityRideValue {
        let estimate = rideState.chargeEstimate
        let slot = mobileLiveActivityChargeEstimateSlot(
            phase: estimate.kind.mobileLiveActivityChargePhase,
            connectionState: connectionState.mobileDto
        )
        return value(
            from: slot,
            label: localizedLiveActivityText("live_activity.label.charge"),
            value: estimate.displayValue,
            accessibilityDetail: estimate.displayDetail
        )
    }

    static func value(
        label: String,
        value: String,
        unit: String?,
        normalizedProgress: Double? = nil,
        source: LiveActivityRideValueSource,
        connectionState: LiveActivityRideConnectionState,
        state: LiveActivityRideValueState? = nil,
        accessibilityDetail: String? = nil
    ) -> LiveActivityRideValue {
        let slot = mobileLiveActivityValueSlot(
            source: source.mobileDto,
            connectionState: connectionState.mobileDto,
            explicitState: state?.mobileDto
        )
        return Self.value(
            from: slot,
            label: label,
            value: value,
            unit: unit,
            normalizedProgress: normalizedProgress,
            accessibilityDetail: accessibilityDetail
        )
    }

    private static func value(
        from slot: MobileLiveActivityValueSlotDto,
        label: String,
        value: String? = nil,
        unit: String? = nil,
        normalizedProgress: Double? = nil,
        accessibilityDetail: String? = nil
    ) -> LiveActivityRideValue {
        let state = LiveActivityRideValueState(slot.state)
        let source = LiveActivityRideValueSource(slot.source)
        let text: String
        switch state {
        case .available, .stale:
            text = value ?? "--"
        case .notApplicable:
            text = localizedLiveActivityText("live_activity.value.not_applicable")
        case .unavailable, .deferred:
            text = "--"
        }
        return LiveActivityRideValue(
            label: label,
            value: text,
            unit: unit,
            normalizedProgress: (state == .available || state == .stale) ? normalizedProgress : nil,
            accessibilityDetail: accessibilityDetail,
            state: state,
            source: source
        )
    }

    static func percentageString<T: BinaryInteger>(fromPercent percent: T) -> String {
        RideUnits.percentText(percent)
    }

    static func percentageString<T: BinaryInteger>(fromPermille permille: T) -> String {
        RideUnits.permillePercentText(permille)
    }

    static func decimalString<T: BinaryInteger>(fromMillivolts value: T, fractionDigits: Int) -> String {
        RideUnits.voltageText(millivolts: value, fractionDigits: fractionDigits)
    }

    static func decimalString<T: BinaryInteger>(fromMillicelsius value: T, fractionDigits: Int) -> String {
        RideUnits.temperatureText(millicelsius: value, fractionDigits: fractionDigits)
    }

    static func decimalString(_ value: Double, fractionDigits: Int) -> String {
        RideUnits.decimalString(value, fractionDigits: fractionDigits)
    }

    static func temperatureUnit() -> String {
        RideUnits.temperatureUnit
    }

    static func durationString(from duration: MonotonicMilliseconds) -> String {
        RideUnits.durationText(milliseconds: duration.rawValue)
    }
}
