import CutoutMobile
import CutoutMobileFFI
import Foundation

extension WatchSnapshot {
    mutating func setRide(_ ride: MobileRideMapSnapshotDto) {
        let stats = ride.liveActivityStatistics
        let summary = ride.summary
        recording = ride.state == .active
        duration = RideUnits.durationText(milliseconds: stats?.durationMilliseconds ?? summary.durationMilliseconds)
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: RideUnits.speedUnit)
        let summaryDistanceMillimetres: Int64? =
            if summary.pointCount > 0, summary.distanceMeters.isFinite {
                Int64(max(0, summary.distanceMeters * 1000).rounded())
            } else {
                nil
            }
        let liveDistanceMillimetres = stats.map { Int64(clamping: $0.distanceMillimetres) }
        if let distanceMillimetres = liveDistanceMillimetres ?? summaryDistanceMillimetres {
            distance = RideUnits.distanceText(millimeters: distanceMillimetres, unit: distanceUnit) + " " + distanceUnit
        }
        average = summary.averageSpeedMillimetresPerSecond.map {
            RideUnits.speedText(millimetresPerSecond: Int64(clamping: $0)) + " " + RideUnits.speedUnit
        }
    }

    mutating func setTelemetry(_ display: RideDisplayState, now: MonotonicMilliseconds, board: Bool) {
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
        unit = RideUnits.speedUnit
        if let raw = t.speed, include(t.speedObservedAt) {
            speed = RideUnits.speedValue(millimetersPerSecond: raw.value)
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
        let age = now.rawValue - min(now.rawValue, oldest)
        expires = sent.addingTimeInterval(
            (Double(RideTelemetryFreshnessPolicy.staleAfter.rawValue) - Double(age)) / 1000)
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
                let changed = lastState != frame.state
                if notice == nil && (contextDue || changed || force) {
                    try session.updateApplicationContext([WatchSnapshot.key: try JSONEncoder().encode(frame)])
                    lastContext = now
                    lastState = frame.state
                }
                if session.isReachable {
                    frame.notice = notice
                    session.sendMessageData(try JSONEncoder().encode(frame), replyHandler: nil) { [log] error in
                        log.debug("Watch message failed: \(error.localizedDescription)")
                    }
                }
                lastSent = now
            } catch {
                log.error("Watch update failed: \(error.localizedDescription)")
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
    }
#endif
