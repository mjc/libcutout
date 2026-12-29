import CutoutMobile
import CutoutMobileFFI
import Foundation

extension WatchSnapshot {
    mutating func prepareComplications(using delivery: MobileWatchDeliveryHandle) {
        let frameState: MobileWatchFrameStateDto =
            switch state {
            case .idle: .idle
            case .connecting: .connecting
            case .disconnected: .disconnected
            case .live: .live
            case .charging: .charging
            case .delayed: .delayed
            }
        let plan = delivery.complicationPlan(
            observation: .init(
                lifecycle: .init(state: frameState, recording: recording, operatingState: operatingState?.rawValue),
                rideMode: rideMode.rawValue, unit: unit, speed: speed, battery: battery.map { UInt8(clamping: $0) },
                voltage: voltage, current: current, power: power, watts: watts, margin: margin,
                duration: duration, distance: distance, parked: isParkedState))
        complication = ComplicationPlan(
            lifecycleID: plan.lifecycleId, observationID: plan.observationId,
            publishReadings: plan.publishReadings, reloadInterval: plan.reloadIntervalSeconds,
            writeInterval: plan.writeIntervalSeconds)
    }

    mutating func setRideMode(vehicleKind: MobileVehicleKindDto) {
        switch mobileHorizonRideMode(vehicleKind: vehicleKind) {
        case .unavailable: rideMode = .unavailable
        case .balance: rideMode = .balance
        case .drive: rideMode = .drive
        }
    }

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
        alarmThresholdPermille: UInt16? = nil,
        legacyAlarmLimitPercent: UInt8? = nil,
        operatingProjection: MobileHorizonOperatingProjectionDto? = nil,
        displayKind: MobileRideDisplayKindDto = .unknown,
        isDemoTelemetryLost: Bool = false,
        connection: ConnectionSnapshot? = nil
    ) {
        operatingState = nil
        isParkedState = nil
        isMovingState = nil
        speed = nil
        speedText = nil
        unit = ""
        battery = nil
        voltage = nil
        current = nil
        power = nil
        watts = nil
        motor = nil
        controller = nil
        margin = nil
        marginText = nil
        duty = nil
        footpad = nil
        isBalancing = false
        warningTitle = nil
        warningCritical = false
        resolvedHeadroomSeverity = nil
        showsWarningRing = nil
        if isDemoTelemetryLost {
            state = .delayed
            return
        }
        guard let t = display.telemetry, let observed = t.at ?? display.lastUpdate else {
            state = .connecting
            return
        }
        let inputs = RideCockpitTelemetryFormatter.batteryInputs(t)
        let ride = EucRideScreenState(phase: .live, displayState: display)
        let ridge = horizonFootpadProjection(telemetry: t, vehicleKind: vehicleKind, now: now)
        let pad = ridge.mode == .hidden ? nil : t.footpad
        let input = MobileWatchInstrumentInputDto(
            timing: MobileHorizonWristInputDto(
                displayIsLive: connection == nil,
                connection: connection,
                speedMmPerS: t.speed?.value,
                speedAtMs: t.speedObservedAt?.rawValue,
                pwmPermille: t.pwm?.permille,
                pwmAtMs: t.pwmObservedAt?.rawValue,
                tripDistanceMm: nil,
                reported: inputs.reported,
                estimated: inputs.estimated,
                sampleAtMs: observed.rawValue,
                voltageAtMs: t.voltage == nil ? nil : t.voltageObservedAt?.rawValue,
                currentAtMs: t.batteryCurrent == nil ? nil : t.batteryCurrentObservedAt?.rawValue,
                powerAtMs: nil,
                motorTemperatureAtMs: t.motorTemperature == nil ? nil : t.motorTemperatureObservedAt?.rawValue,
                controllerTemperatureAtMs: t.controllerTemperature == nil
                    ? nil : t.controllerTemperatureObservedAt?.rawValue,
                footpadContactAtMs: pad?.contactState == nil ? nil : t.footpadContactObservedAt?.rawValue,
                footpadAdc1AtMs: pad?.adc1Milliunits == nil ? nil : t.footpadAdc1ObservedAt?.rawValue,
                footpadAdc2AtMs: pad?.adc2Milliunits == nil ? nil : t.footpadAdc2ObservedAt?.rawValue,
                nowMs: now.rawValue,
                nowEpochMs: Int64(sent.timeIntervalSince1970 * 1_000)
            ),
            flow: t.horizonPowerFlowInput(now: now),
            vehicleKind: vehicleKind,
            displayKind: displayKind,
            operating: operatingProjection,
            chargeMode: t.chargeMode?.mobileValue,
            ridge: ridge,
            warning: t.vescWarning ?? .none,
            stop: t.vescStopReason ?? .none,
            board: board,
            useMetricUnits: useMetricUnits,
            headroomPermille: ride.pwmHeadroomPermille.map { UInt16(clamping: $0) },
            alarmThresholdPermille: alarmThresholdPermille,
            alarmLimitPercent: legacyAlarmLimitPercent
        )
        guard let instruments = mobileWatchInstruments(input: input) else {
            state = .delayed
            return
        }
        let wristFrame = instruments.frame
        speed = instruments.speed?.value
        speedText = instruments.speed?.text
        if let selectedBattery = wristFrame.battery {
            battery = Int(selectedBattery.percent)
        }
        if wristFrame.voltageFresh {
            voltage = t.voltage.map { RideUnits.voltageText(millivolts: $0.value) + " V" }
        }
        if wristFrame.currentFresh {
            current = t.batteryCurrent?.displayText
        }
        watts = instruments.power?.value
        power = instruments.power?.text
        state = instruments.charging ? .charging : .live
        setRideMode(vehicleKind: vehicleKind)
        operatingState =
            switch instruments.operatingState {
            case .parked: .parked
            case .charging: .charging
            case .riding: .riding
            case .standing: .standing
            case .unknown: .unknown
            }
        isParkedState = instruments.operatingState == .parked
        isMovingState = instruments.trailFlowing
        unit = RideUnits.speedUnit(useMetricUnits: useMetricUnits)
        if wristFrame.motorTemperatureFresh {
            motor = t.motorTemperature.map { rideTemperatureDisplay(millicelsius: $0.value).text + "°C" }
        }
        if wristFrame.controllerTemperatureFresh {
            controller = t.controllerTemperature.map {
                rideTemperatureDisplay(millicelsius: $0.value).text + "°C"
            }
        }
        marginName = board ? "Duty" : "PWM"
        duty = wristFrame.pwmPermille.map { RideUnits.permillePercentText($0) + "%" }
        margin = instruments.headroom?.value
        marginText = instruments.headroom.map { $0.text + "%" }
        resolvedHeadroomSeverity =
            switch instruments.margin.severity {
            case .healthy: .healthy
            case .caution: .caution
            case .alarm: .critical
            case .stale, .unavailable: nil
            }
        showsWarningRing = instruments.margin.showsWarningRing
        footpad = instruments.footpad.flatMap(Self.projectFootpad)
        isBalancing = instruments.balancing
        warningTitle = instruments.warning?.title
        warningCritical = instruments.warning?.critical ?? false
        expires = sent.addingTimeInterval(Double(wristFrame.validUntilEpochMs - wristFrame.nowEpochMs) / 1000)
    }

    private static func projectFootpad(_ ridge: MobileHorizonFootpadRidgeDto) -> Footpad? {
        let mode: Footpad.Mode
        switch ridge.mode {
        case .hidden: return nil
        case .unavailable: mode = .unavailable
        case .contactOnly: mode = .contactOnly
        case .analog: mode = .analog
        }
        let contactAvailable = ridge.contactSummary != .unavailable
        return Footpad(
            mode: mode,
            leftContact: contactAvailable ? ridge.leftContact : nil,
            rightContact: contactAvailable ? ridge.rightContact : nil,
            leftIntensity: ridge.leftChannelAvailable ? Double(ridge.leftGlowPermille) / 1000 : nil,
            rightIntensity: ridge.rightChannelAvailable ? Double(ridge.rightGlowPermille) / 1000 : nil)
    }

}

#if os(iOS)
    import WatchConnectivity
    import OSLog

    @MainActor
    final class WatchPublisher: NSObject, WCSessionDelegate {
        private let snapshot: () -> WatchSnapshot?
        private let delivery = MobileWatchDeliveryHandle()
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
            let now = Self.monotonicMilliseconds
            guard
                delivery.shouldBuildFrame(
                    nowMs: now,
                    reachable: session.isReachable,
                    force: force,
                    hasNotice: notice != nil)
            else { return }
            guard var frame = snapshot() else { return }
            let transition = MobileWatchTransitionStateDto(
                state: frame.state.rawValue,
                rideMode: frame.rideMode.rawValue,
                operatingState: frame.operatingState?.rawValue,
                recording: frame.recording,
                isParked: frame.isParked,
                isBalancing: frame.isBalancing,
                warningTitle: frame.warningTitle,
                warningCritical: frame.warningCritical,
                showsWarningRing: frame.showsWarningRing)
            let decision = delivery.decide(
                nowMs: now,
                transition: transition,
                reachable: session.isReachable,
                force: force,
                hasNotice: notice != nil)

            guard decision.updateApplicationContext || decision.sendMessage else { return }
            if decision.includeNotice { frame.notice = notice }
            guard let frameData = encodeFrame(frame) else { return }
            if decision.updateApplicationContext {
                do {
                    try session.updateApplicationContext([WatchSnapshot.key: frameData])
                    delivery.recordApplicationContextResult(nowMs: now, transition: transition, succeeded: true)
                } catch {
                    delivery.recordApplicationContextResult(nowMs: now, transition: transition, succeeded: false)
                    log.error("Watch context update failed: \(error.localizedDescription)")
                    return
                }
            }

            guard decision.sendMessage else { return }
            Self.sendFrameData(frameData, session: session, log: log)
            delivery.recordMessageDispatched(nowMs: now)
        }

        private func encodeFrame(_ snapshot: WatchSnapshot) -> Data? {
            var frame = snapshot
            frame.prepareComplications(using: delivery)
            return try? JSONEncoder().encode(frame)
        }

        private static var monotonicMilliseconds: UInt64 {
            DispatchTime.now().uptimeNanoseconds / 1_000_000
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
                if let frame = self.snapshot(), let encoded = self.encodeFrame(frame) {
                    reply.handler(encoded)
                    self.delivery.recordMessageDispatched(nowMs: Self.monotonicMilliseconds)
                } else {
                    reply.handler(Data())
                }
            }
        }
    }
#endif
