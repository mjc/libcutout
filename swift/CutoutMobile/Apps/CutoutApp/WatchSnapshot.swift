import Foundation

/// Only presentation values cross the paired link. No device identifiers, route or commands.
struct WatchSnapshot: Codable, Equatable, Sendable {
    static let key = "ride.v1"
    static let group = "group.lol.cutout.app.watch"
    enum State: String, Codable, Sendable {
        case idle, connecting, disconnected, live, charging, delayed
    }

    enum RideMode: String, Codable, Equatable, Sendable {
        case balance, drive
    }

    enum OperatingState: String, Codable, Equatable, Sendable {
        case unknown, parked, standing, riding, charging
    }

    struct Footpad: Codable, Equatable, Sendable {
        enum Mode: String, Codable, Equatable, Sendable {
            case hidden, unavailable, contactOnly, analog
        }

        var mode: Mode
        /// Explicit contact availability: `nil` means contact state is unavailable.
        var leftContact: Bool?
        var rightContact: Bool?
        /// Independent analog intensity in `0...1`; `nil` when unavailable or contact-only.
        var leftIntensity: Double?
        var rightIntensity: Double?
    }

    struct Notice: Codable, Equatable, Sendable {
        var created = Date()
        var title: String
        var body: String
        var critical: Bool
        var saved = false
        var distance: String?
        var duration: String?
        var average: String?
        var peak: String?

        func visible(on frame: WatchSnapshot, at date: Date) -> Bool {
            if saved { return date.timeIntervalSince(created) < 30 }
            return frame.state == .live && frame.fresh(at: date)
                && date.timeIntervalSince(created) < 5
        }
    }

    var sent: Date
    var expires: Date
    var state: State
    var rideMode: RideMode = .balance
    var operatingState: OperatingState?
    var footpad: Footpad?
    var isBalancing = false
    var isParkedState: Bool?
    var isMovingState: Bool?
    var speed: Double?
    var unit = ""
    var battery: Int?
    var voltage: String?
    var current: String?
    var power: String?
    var watts: Double?
    var motor: String?
    var controller: String?
    var margin: Double?
    var marginName = "PWM"
    var minimum: String?
    var duty: String?
    var duration: String?
    var recording = false
    var distance: String?
    var average: String?
    var peak: String?
    var alarmLimit: Int?
    var alarmsEnabled = false
    var authorized = false
    var criticalHeadroomPercent: Double?
    var warningEvaluated: Bool?
    var warningTitle: String?
    var warningCritical = false
    var notice: Notice?

    enum ComplicationInstrument: String, CaseIterable, Sendable {
        case battery = "Battery"
        case margin = "Headroom"
        case speed = "Speed"
        case time = "Ride time"
    }

    enum HeadroomSeverity: Equatable, Sendable {
        case healthy, caution, critical
    }

    init(
        sent: Date,
        expires: Date,
        state: State,
        rideMode: RideMode = .balance,
        operatingState: OperatingState? = nil,
        footpad: Footpad? = nil,
        isBalancing: Bool = false,
        isParkedState: Bool? = nil,
        isMovingState: Bool? = nil,
        speed: Double? = nil,
        unit: String = "",
        battery: Int? = nil,
        voltage: String? = nil,
        current: String? = nil,
        power: String? = nil,
        watts: Double? = nil,
        motor: String? = nil,
        controller: String? = nil,
        margin: Double? = nil,
        marginName: String = "PWM",
        minimum: String? = nil,
        duty: String? = nil,
        duration: String? = nil,
        recording: Bool = false,
        distance: String? = nil,
        average: String? = nil,
        peak: String? = nil,
        alarmLimit: Int? = nil,
        alarmsEnabled: Bool = false,
        authorized: Bool = false,
        criticalHeadroomPercent: Double? = nil,
        warningEvaluated: Bool? = nil,
        warningTitle: String? = nil,
        warningCritical: Bool = false,
        notice: Notice? = nil
    ) {
        self.sent = sent
        self.expires = expires
        self.state = state
        self.rideMode = rideMode
        self.operatingState = operatingState
        self.footpad = footpad
        self.isBalancing = isBalancing
        self.isParkedState = isParkedState
        self.isMovingState = isMovingState
        self.speed = speed
        self.unit = unit
        self.battery = battery
        self.voltage = voltage
        self.current = current
        self.power = power
        self.watts = watts
        self.motor = motor
        self.controller = controller
        self.margin = margin
        self.marginName = marginName
        self.minimum = minimum
        self.duty = duty
        self.duration = duration
        self.recording = recording
        self.distance = distance
        self.average = average
        self.peak = peak
        self.alarmLimit = alarmLimit
        self.alarmsEnabled = alarmsEnabled
        self.authorized = authorized
        self.criticalHeadroomPercent = criticalHeadroomPercent
        self.warningEvaluated = warningEvaluated
        self.warningTitle = warningTitle
        self.warningCritical = warningCritical
        self.notice = notice
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sent = try c.decode(Date.self, forKey: .sent)
        expires = try c.decode(Date.self, forKey: .expires)
        state = try c.decode(State.self, forKey: .state)
        rideMode = try c.decodeIfPresent(RideMode.self, forKey: .rideMode) ?? .balance
        operatingState = try c.decodeIfPresent(OperatingState.self, forKey: .operatingState)
        footpad = try c.decodeIfPresent(Footpad.self, forKey: .footpad)
        isBalancing = try c.decodeIfPresent(Bool.self, forKey: .isBalancing) ?? false
        speed = try c.decodeIfPresent(Double.self, forKey: .speed)
        unit = try c.decodeIfPresent(String.self, forKey: .unit) ?? ""
        battery = try c.decodeIfPresent(Int.self, forKey: .battery)
        voltage = try c.decodeIfPresent(String.self, forKey: .voltage)
        current = try c.decodeIfPresent(String.self, forKey: .current)
        power = try c.decodeIfPresent(String.self, forKey: .power)
        watts = try c.decodeIfPresent(Double.self, forKey: .watts)
        motor = try c.decodeIfPresent(String.self, forKey: .motor)
        controller = try c.decodeIfPresent(String.self, forKey: .controller)
        margin = try c.decodeIfPresent(Double.self, forKey: .margin)
        marginName = try c.decodeIfPresent(String.self, forKey: .marginName) ?? "PWM"
        minimum = try c.decodeIfPresent(String.self, forKey: .minimum)
        duty = try c.decodeIfPresent(String.self, forKey: .duty)
        duration = try c.decodeIfPresent(String.self, forKey: .duration)
        recording = try c.decodeIfPresent(Bool.self, forKey: .recording) ?? false
        distance = try c.decodeIfPresent(String.self, forKey: .distance)
        average = try c.decodeIfPresent(String.self, forKey: .average)
        peak = try c.decodeIfPresent(String.self, forKey: .peak)
        alarmLimit = try c.decodeIfPresent(Int.self, forKey: .alarmLimit)
        alarmsEnabled = try c.decodeIfPresent(Bool.self, forKey: .alarmsEnabled) ?? false
        authorized = try c.decodeIfPresent(Bool.self, forKey: .authorized) ?? false
        isParkedState = try c.decodeIfPresent(Bool.self, forKey: .isParkedState)
        isMovingState = try c.decodeIfPresent(Bool.self, forKey: .isMovingState)
        criticalHeadroomPercent = try c.decodeIfPresent(Double.self, forKey: .criticalHeadroomPercent)
        warningEvaluated = try c.decodeIfPresent(Bool.self, forKey: .warningEvaluated)
        warningTitle = try c.decodeIfPresent(String.self, forKey: .warningTitle)
        warningCritical = try c.decodeIfPresent(Bool.self, forKey: .warningCritical) ?? false
        notice = try c.decodeIfPresent(Notice.self, forKey: .notice)
    }

    var isParked: Bool {
        state == .live && (isParkedState ?? (operatingState == .parked))
    }

    var hasPadSurface: Bool {
        footpad != nil && footpad?.mode != .hidden
    }

    var isTrailFlowing: Bool {
        switch state {
        case .charging:
            if let isMovingState { return isMovingState }
            guard let battery else { return false }
            return battery > 0 && battery < 100
        case .live where !isParked:
            return isMovingState ?? (abs(speed ?? 0) > 0)
        default:
            return false
        }
    }

    static func headroomThresholds(
        criticalHeadroomPercent: Double?,
        alarmLimit: Int?
    ) -> (critical: Double, caution: Double, inclusive: Bool) {
        if let criticalHeadroomPercent {
            let clamped = max(0, min(100, criticalHeadroomPercent))
            return (clamped, min(100, clamped + 12), true)
        }
        let critical = alarmLimit.map { Double(max(0, 100 - $0)) } ?? 10
        return (max(10, critical), max(15, critical + 5), false)
    }

    static func headroomSeverity(
        for value: Double?,
        criticalHeadroomPercent: Double?,
        alarmLimit: Int?
    ) -> HeadroomSeverity {
        guard let value else { return .healthy }
        let thresholds = headroomThresholds(
            criticalHeadroomPercent: criticalHeadroomPercent,
            alarmLimit: alarmLimit
        )
        if thresholds.inclusive {
            if value <= thresholds.critical { return .critical }
            if value <= thresholds.caution { return .caution }
            return .healthy
        }
        if value < thresholds.critical { return .critical }
        if value < thresholds.caution { return .caution }
        return .healthy
    }

    static func headroomWarning(
        for margin: Double?,
        marginName: String,
        criticalHeadroomPercent: Double?,
        alarmLimit: Int?
    ) -> (title: String, critical: Bool)? {
        guard margin != nil else { return nil }
        switch headroomSeverity(
            for: margin,
            criticalHeadroomPercent: criticalHeadroomPercent,
            alarmLimit: alarmLimit
        ) {
        case .critical: return ("\(marginName) low", true)
        case .caution: return ("\(marginName) caution", false)
        case .healthy: return nil
        }
    }

    var headroomThresholds: (critical: Double, caution: Double, inclusive: Bool) {
        Self.headroomThresholds(criticalHeadroomPercent: criticalHeadroomPercent, alarmLimit: alarmLimit)
    }

    func headroomSeverity(for value: Double? = nil) -> HeadroomSeverity {
        Self.headroomSeverity(
            for: value ?? margin,
            criticalHeadroomPercent: criticalHeadroomPercent,
            alarmLimit: alarmLimit
        )
    }

    var activeWarning: (title: String, critical: Bool)? {
        guard state == .live else { return nil }
        if let warningTitle, !warningTitle.isEmpty {
            return (warningTitle, warningCritical)
        }
        if warningEvaluated == true {
            return nil
        }
        return Self.headroomWarning(
            for: margin,
            marginName: marginName,
            criticalHeadroomPercent: criticalHeadroomPercent,
            alarmLimit: alarmLimit
        )
    }

    var wristPowerText: String? {
        if let watts {
            if abs(watts) < 1000 {
                return "\(Int(watts.rounded())) W"
            }
            return power ?? "\(String(format: "%.1f", watts / 1000)) kW"
        }
        return power
    }

    func fresh(at date: Date) -> Bool {
        date >= sent.addingTimeInterval(-1) && date < expires
    }

    /// Only the phone's current ride can populate the speed face preview.
    func speedFace(at date: Date) -> Self {
        guard state == .live, fresh(at: date) else {
            return Self(sent: sent, expires: expires, state: .idle)
        }
        return self
    }

    var hasObservedComplicationValue: Bool {
        speed != nil || battery != nil || margin != nil || voltage != nil || current != nil || watts != nil
            || duration != nil
    }

    func hasComplicationReading(for instrument: ComplicationInstrument) -> Bool {
        switch instrument {
        case .battery: battery != nil
        case .margin: margin != nil
        case .speed: speed != nil
        case .time: duration != nil
        }
    }

    static func complicationReloadDelay(lastReload: Date, now: Date, minimumInterval: TimeInterval) -> TimeInterval {
        max(0, minimumInterval - now.timeIntervalSince(lastReload))
    }

    func complicationObservationChanged(comparedTo previous: Self?) -> Bool {
        guard let previous else { return true }
        return previous.state != state
            || previous.unit != unit
            || previous.speed != speed
            || previous.battery != battery
            || previous.margin != margin
            || previous.duration != duration
            || previous.distance != distance
            || previous.operatingState != operatingState
    }

    static func receive(_ data: Data, after previous: Self?, at date: Date) -> Self? {
        guard let next = try? JSONDecoder().decode(Self.self, from: data),
            next.sent <= date.addingTimeInterval(1),
            previous.map({ next.sent > $0.sent || $0.sent > date.addingTimeInterval(1) }) ?? true
        else { return nil }
        return next
    }
}
