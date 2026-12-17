import CutoutMobile
import CutoutMobileFFI
import Foundation

extension WatchSnapshot {
    mutating func setRide(_ ride: MobileRideMapSnapshotDto, useMetricUnits: Bool = false) {
        let stats = ride.liveActivityStatistics
        let summary = ride.summary
        recording = ride.state == .active
        duration = RideUnits.durationText(milliseconds: stats?.durationMilliseconds ?? summary.durationMilliseconds)
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let summaryDistanceMillimetres: Int64? =
            if summary.pointCount > 0, summary.distanceMeters.isFinite {
                Int64(max(0, summary.distanceMeters * 1000).rounded())
            } else {
                nil
            }
        let liveDistanceMillimetres = stats.map { Int64(clamping: $0.distanceMillimetres) }
        if let distanceMillimetres = liveDistanceMillimetres ?? summaryDistanceMillimetres {
            distance =
                RideUnits.distanceText(millimeters: distanceMillimetres, useMetricUnits: useMetricUnits)
                + " " + distanceUnit
        }
        let speedUnit = RideUnits.speedUnit(useMetricUnits: useMetricUnits)
        average = summary.averageSpeedMillimetresPerSecond.map {
            RideUnits.speedText(millimetersPerSecond: Int64(clamping: $0), useMetricUnits: useMetricUnits)
                + " " + speedUnit
        }
    }

    mutating func setTelemetry(
        _ display: RideDisplayState,
        now: MonotonicMilliseconds,
        board: Bool,
        vehicleKind: MobileVehicleKindDto = .unknown,
        useMetricUnits: Bool = false,
        alarmThresholdPermille: UInt16 = 100
    ) {
        guard let t = display.telemetry, let observed = t.at ?? display.lastUpdate else {
            state = .connecting
            return
        }
        func fresh(_ timestamp: MonotonicMilliseconds?) -> Bool {
            RideDisplayPolicy.telemetryIsFresh(observedAt: timestamp ?? observed, now: now)
        }
        guard fresh(observed) else {
            state = .delayed
            return
        }
        // Republishing a cached sample must never restart its freshness window.
        var oldest = observed.rawValue
        func include(_ stamp: MonotonicMilliseconds?) -> Bool {
            guard fresh(stamp) else { return false }
            oldest = min(oldest, stamp?.rawValue ?? observed.rawValue)
            return true
        }
        let ride = EucRideScreenState(phase: .live, displayState: display)
        state = ride.operatingState == .charging ? .charging : .live
        rideMode = mobileHorizonRideMode(vehicleKind: vehicleKind) == .balance ? .balance : .drive
        operatingState = Self.mapOperatingState(ride.operatingState)
        unit = RideUnits.speedUnit(useMetricUnits: useMetricUnits)
        if let raw = t.speed, include(t.speedObservedAt) {
            let displaySpeed = rideSpeedDisplayForUnits(
                millimetresPerSecond: Int64(raw.value), useMetricUnits: useMetricUnits)
            var scale = 1.0
            for _ in 0..<displaySpeed.fractionDigits { scale *= 10 }
            speed = scale > 0 ? Double(displaySpeed.scaled) / scale : 0
        }
        let batteryObservedAt =
            t.batteryLevelReported != nil
            ? t.batteryLevelReportedObservedAt
            : t.batteryLevelEstimatedObservedAt
        if include(batteryObservedAt) {
            battery = (t.batteryLevelReported ?? t.batteryLevelEstimated).map { Int($0.value) }
        }
        if include(t.voltageObservedAt) {
            voltage = t.voltage.map { RideUnits.voltageText(millivolts: $0.value) + " V" }
        }
        if include(t.batteryCurrentObservedAt) {
            current = t.batteryCurrent?.displayText
        }
        func publishPower(_ raw: Power) {
            watts = Double(raw.value) / 1000
            power = RideUnits.powerText(milliwatts: raw.value, fractionDigits: 2) + " " + RideUnits.powerUnit
        }
        switch t.powerPresentation {
        case .calculatedPackCurrent(let raw):
            if let voltageObservedAt = t.voltageObservedAt,
                let currentObservedAt = t.batteryCurrentObservedAt,
                include(voltageObservedAt), include(currentObservedAt)
            {
                publishPower(raw)
            }
        case .calculated(let raw), .estimated(let raw), .reported(let raw):
            if let powerObservedAt = t.powerObservedAt, include(powerObservedAt) {
                publishPower(raw)
            }
        case .unavailable:
            break
        }
        if include(t.motorTemperatureObservedAt) {
            motor = t.motorTemperature.map { RideUnits.temperatureText(millicelsius: $0.value) + "°C" }
        }
        if include(t.controllerTemperatureObservedAt) {
            controller = t.controllerTemperature.map {
                RideUnits.temperatureText(millicelsius: $0.value) + "°C"
            }
        }
        marginName = board ? "Duty" : "PWM"
        if include(t.pwmObservedAt) {
            margin = ride.pwmHeadroomPermille.map { Double($0) / 10 }
            duty = t.pwm.map { RideUnits.permillePercentText($0.permille) + "%" }
        }
        if state == .live {
            footpad = Self.projectFootpad(t.footpad, vehicleKind: vehicleKind)
            // Engagement on a pad-capable board requires explicit Riding/Running evidence.
            isBalancing = footpad != nil && operatingState == .riding
            let warning = Self.resolveWarning(
                telemetry: t,
                operatingState: ride.operatingState,
                margin: margin,
                marginName: marginName,
                alarmThresholdPermille: alarmThresholdPermille
            )
            warningTitle = warning?.title
            warningCritical = warning?.critical ?? false
        }
        let age = now.rawValue - min(now.rawValue, oldest)
        expires = sent.addingTimeInterval(
            (Double(RideTelemetryFreshnessPolicy.staleAfter.rawValue) - Double(age)) / 1000)
    }

    private static func mapOperatingState(_ state: RideOperatingState) -> OperatingState {
        switch state {
        case .unknown: .unknown
        case .parked: .parked
        case .standing: .standing
        case .riding: .riding
        case .charging: .charging
        }
    }

    private static func projectFootpad(
        _ footpad: FootpadTelemetry?,
        vehicleKind: MobileVehicleKindDto
    ) -> Footpad? {
        let contact = footpad?.contactState.map { state -> MobileFootpadContactState in
            switch state {
            case .none: .none
            case .left: .left
            case .right: .right
            case .both: .both
            }
        }
        let dto = footpad.map {
            MobileFootpadTelemetryDto(
                state: $0.state,
                contactState: contact,
                adc1Milliunits: $0.adc1Milliunits,
                adc2Milliunits: $0.adc2Milliunits
            )
        }
        let ridge = mobileProjectHorizonFootpadRidge(
            vehicleKind: vehicleKind, footpad: dto, isStale: false)
        switch ridge.mode {
        case .hidden:
            return nil
        case .unavailable:
            return Footpad(
                mode: .unavailable,
                leftContact: nil, rightContact: nil,
                leftIntensity: nil, rightIntensity: nil)
        case .contactOnly:
            let contactAvailable = ridge.contactSummary != .unavailable
            return Footpad(
                mode: .contactOnly,
                leftContact: contactAvailable ? ridge.leftContact : nil,
                rightContact: contactAvailable ? ridge.rightContact : nil,
                leftIntensity: nil, rightIntensity: nil)
        case .analog:
            let contactAvailable = ridge.contactSummary != .unavailable
            return Footpad(
                mode: .analog,
                leftContact: contactAvailable ? ridge.leftContact : nil,
                rightContact: contactAvailable ? ridge.rightContact : nil,
                leftIntensity: footpad?.adc1Milliunits != nil
                    ? Double(ridge.leftGlowPermille) / 1000 : nil,
                rightIntensity: footpad?.adc2Milliunits != nil
                    ? Double(ridge.rightGlowPermille) / 1000 : nil)
        }
    }

    private static func resolveWarning(
        telemetry t: TelemetrySnapshot,
        operatingState: RideOperatingState,
        margin: Double?,
        marginName: String,
        alarmThresholdPermille: UInt16
    ) -> (title: String, critical: Bool)? {
        if let warning = t.vescWarning {
            switch warning {
            case .mosfetTemperature: return ("Controller hot", true)
            case .motorTemperature: return ("Motor hot", true)
            case .temperaturePushback: return ("Controller warm", false)
            case .dutyPushback: return ("Duty pushback", false)
            case .speedPushback: return ("Speed pushback", false)
            case .lowVoltage: return ("Low voltage", true)
            case .highVoltage: return ("High voltage", true)
            case .current: return ("High current", false)
            case .wheelslip: return ("Wheelslip", true)
            case .sensors: return ("Sensor fault", true)
            case .lowBattery: return ("Low battery", false)
            case .error: return ("Board error", true)
            case .bmsConnection: return ("BMS offline", true)
            case .none, .unknown: break
            }
        }
        if operatingState != .parked, let stopReason = t.vescStopReason {
            switch stopReason {
            case .none: break
            case .pitch: return ("Pitch stop", true)
            case .roll: return ("Roll stop", true)
            case .switchHalf, .switchFull:
                if mobileRideShowsFootpadStop(
                    operatingState: operatingState.coreDto,
                    speedMmPerS: t.speed?.value
                ) {
                    return ("Footpad off", false)
                }
            case .reverse: return ("Reverse stop", false)
            case .quickStop: return ("Quick stop", false)
            }
        }
        guard let margin else { return nil }
        let alarmPercent = Double(alarmThresholdPermille) / 10
        if margin <= alarmPercent {
            return ("\(marginName) low", true)
        }
        if margin <= alarmPercent + 12 {
            return ("\(marginName) caution", false)
        }
        return nil
    }
}

extension RideOperatingState {
    fileprivate var coreDto: CutoutMobileFFI.RideOperatingState {
        switch self {
        case .unknown: .unknown
        case .parked: .parked
        case .standing: .standing
        case .riding: .riding
        case .charging: .charging
        }
    }
}

#if os(iOS)
    import WatchConnectivity
    import OSLog

    @MainActor
    final class WatchPublisher: NSObject, WCSessionDelegate {
        private let snapshot: () -> WatchSnapshot?
        private var lastSent = Date.distantPast
        private var lastContext = Date.distantPast
        private var lastState: WatchSnapshot.State?
        private var lastOperatingState: WatchSnapshot.OperatingState?
        private var lastWarningTitle: String?
        private let log = Logger(subsystem: "lol.cutout.app", category: "Watch")

        init(snapshot: @escaping () -> WatchSnapshot?) {
            self.snapshot = snapshot
            super.init()
            guard WCSession.isSupported() else { return }
            WCSession.default.delegate = self
            WCSession.default.activate()
        }

        func publish(force: Bool = false, notice: WatchSnapshot.Notice? = nil) {
            guard WCSession.isSupported() else { return }
            let session = WCSession.default
            guard session.activationState == .activated, session.isPaired, session.isWatchAppInstalled else { return }
            let now = Date()
            let contextDue = now.timeIntervalSince(lastContext) >= 15
            guard
                force || notice != nil || contextDue
                    || (session.isReachable && now.timeIntervalSince(lastSent) >= 0.5),
                var frame = snapshot()
            else { return }
            do {
                let changed =
                    lastState != frame.state
                    || lastOperatingState != frame.operatingState
                    || lastWarningTitle != frame.warningTitle
                if notice == nil && (contextDue || changed || force) {
                    try session.updateApplicationContext([WatchSnapshot.key: try JSONEncoder().encode(frame)])
                    lastContext = now
                    lastState = frame.state
                    lastOperatingState = frame.operatingState
                    lastWarningTitle = frame.warningTitle
                }
                if session.isReachable {
                    frame.notice = notice
                    let encoded = try JSONEncoder().encode(frame)
                    Self.sendFrameData(encoded, session: session, log: log)
                }
                lastSent = now
            } catch {
                log.error("Watch update failed: \(error.localizedDescription)")
            }
        }

        private nonisolated static func sendFrameData(_ data: Data, session: WCSession, log: Logger) {
            session.sendMessageData(data, replyHandler: nil) { error in
                log.debug("Watch message failed: \(error.localizedDescription)")
            }
        }

        nonisolated func session(
            _ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?
        ) {
            Task { @MainActor in self.publish(force: true) }
        }
        nonisolated func sessionDidBecomeInactive(_ session: WCSession) {}
        nonisolated func sessionDidDeactivate(_ session: WCSession) { session.activate() }
        nonisolated func sessionReachabilityDidChange(_ session: WCSession) {
            Task { @MainActor in self.publish(force: true) }
        }
        nonisolated func sessionWatchStateDidChange(_ session: WCSession) {
            Task { @MainActor in self.publish(force: true) }
        }
        nonisolated func session(_ session: WCSession, didReceiveMessageData data: Data) {
            guard data == Data(WatchSnapshot.key.utf8) else { return }
            Task { @MainActor in self.publish(force: true) }
        }
        nonisolated func session(
            _ session: WCSession, didReceiveMessageData data: Data, replyHandler: @escaping (Data) -> Void
        ) {
            guard data == Data(WatchSnapshot.key.utf8) else {
                replyHandler(Data())
                return
            }
            struct UncheckedReply: @unchecked Sendable {
                let handler: (Data) -> Void
            }
            let reply = UncheckedReply(handler: replyHandler)
            Task { @MainActor in
                if let frame = self.snapshot(), let encoded = try? JSONEncoder().encode(frame) {
                    reply.handler(encoded)
                } else {
                    reply.handler(Data())
                }
                self.publish(force: true)
            }
        }
    }
#endif
