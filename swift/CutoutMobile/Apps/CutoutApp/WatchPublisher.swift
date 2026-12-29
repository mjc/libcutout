import CutoutMobile
import CutoutMobileFFI
import Foundation

extension WatchSnapshot {
    mutating func setRideMode(vehicleKind: MobileVehicleKindDto, isRefloatPackage: Bool = false) {
        let resolvedKind = mobileResolveHorizonVehicleKind(
            vehicleKind: vehicleKind,
            isRefloatPackage: isRefloatPackage,
            hasFootpad: false
        )
        switch mobileHorizonRideMode(vehicleKind: resolvedKind) {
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
        isRefloatPackage: Bool = false,
        isDemoTelemetryLost: Bool = false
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
        let batteryReported = t.batteryLevelReported.map {
            MobileHorizonBatteryReadingDto(percent: $0.value, observedAtMs: t.batteryLevelReportedObservedAt?.rawValue)
        }
        let batteryEstimated = t.batteryLevelEstimated.map {
            MobileHorizonBatteryReadingDto(percent: $0.value, observedAtMs: t.batteryLevelEstimatedObservedAt?.rawValue)
        }
        let powerObservedAt: MonotonicMilliseconds?
        switch t.powerPresentation {
        case .calculatedPackCurrent:
            powerObservedAt = nil
        case .calculated, .estimated, .reported:
            powerObservedAt = t.powerObservedAt
        case .unavailable:
            powerObservedAt = nil
        }
        let wristFrame = mobileResolveHorizonWristFrame(
            input: MobileHorizonWristInputDto(
                displayIsLive: true,
                connection: nil,
                speedMmPerS: t.speed?.value,
                speedAtMs: t.speedObservedAt?.rawValue,
                pwmPermille: t.pwm?.permille,
                pwmAtMs: t.pwmObservedAt?.rawValue,
                tripDistanceMm: nil,
                reported: batteryReported,
                estimated: batteryEstimated,
                sampleAtMs: observed.rawValue,
                voltageAtMs: t.voltage == nil ? nil : t.voltageObservedAt?.rawValue,
                currentAtMs: t.batteryCurrent == nil ? nil : t.batteryCurrentObservedAt?.rawValue,
                powerAtMs: powerObservedAt?.rawValue,
                motorTemperatureAtMs: t.motorTemperature == nil ? nil : t.motorTemperatureObservedAt?.rawValue,
                controllerTemperatureAtMs: t.controllerTemperature == nil
                    ? nil : t.controllerTemperatureObservedAt?.rawValue,
                footpadContactAtMs: t.footpad?.contactState == nil ? nil : t.footpadContactObservedAt?.rawValue,
                footpadAdc1AtMs: t.footpad?.adc1Milliunits == nil ? nil : t.footpadAdc1ObservedAt?.rawValue,
                footpadAdc2AtMs: t.footpad?.adc2Milliunits == nil ? nil : t.footpadAdc2ObservedAt?.rawValue,
                nowMs: now.rawValue,
                nowEpochMs: Int64(sent.timeIntervalSince1970 * 1_000)
            )
        )
        guard wristFrame.sampleFresh else {
            state = .delayed
            return
        }
        let ride = EucRideScreenState(phase: .live, displayState: display)
        let resolvedKind = mobileResolveHorizonVehicleKind(
            vehicleKind: vehicleKind,
            isRefloatPackage: isRefloatPackage,
            hasFootpad: false
        )
        let footpadContactFresh = wristFrame.footpadContactFresh
        let freshSpeedRaw = wristFrame.speedMmPerS.map { Speed(value: $0) }
        if let raw = freshSpeedRaw {
            let displaySpeed = rideSpeedDisplayForUnits(
                millimetresPerSecond: Int64(raw.value), useMetricUnits: useMetricUnits)
            var scale = 1.0
            for _ in 0..<displaySpeed.fractionDigits { scale *= 10 }
            speed = scale > 0 ? Double(displaySpeed.scaled) / scale : 0
            speedText = displaySpeed.text
        }
        if let selectedBattery = wristFrame.battery {
            battery = Int(selectedBattery.percent)
        }
        if wristFrame.voltageFresh {
            voltage = t.voltage.map { RideUnits.voltageText(millivolts: $0.value) + " V" }
        }
        if wristFrame.currentFresh {
            current = t.batteryCurrent?.displayText
        }
        var freshPowerMilliwatts: Int64?
        func publishPower(_ raw: Power) {
            freshPowerMilliwatts = raw.value
            watts = Double(raw.value) / 1000
            power = RideUnits.powerText(milliwatts: raw.value, fractionDigits: 2) + " " + RideUnits.powerUnit
        }
        switch t.powerPresentation {
        case .calculatedPackCurrent(let raw):
            if wristFrame.voltageFresh, wristFrame.currentFresh {
                publishPower(raw)
            }
        case .calculated(let raw), .estimated(let raw), .reported(let raw):
            if wristFrame.powerFresh {
                publishPower(raw)
            }
        case .unavailable:
            break
        }
        let projection: MobileHorizonOperatingProjectionDto
        if let operatingProjection {
            projection = operatingProjection
        } else {
            let footpadActive =
                footpadContactFresh
                && (t.footpad?.contactState == .left
                    || t.footpad?.contactState == .right
                    || t.footpad?.contactState == .both)
            let speedMmPerS = freshSpeedRaw.map { RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: $0.value) }
            projection = mobileProjectHorizonOperatingState(
                input: makeHorizonOperatingInput(
                    condition: .live,
                    vehicleKind: resolvedKind,
                    operatingState: t.operatingState,
                    chargeMode: t.chargeMode,
                    speedMmPerS: speedMmPerS,
                    powerMilliwatts: freshPowerMilliwatts,
                    batteryPercent: battery.map { UInt8(clamping: max(0, min(100, $0))) },
                    isRefloatPackage: isRefloatPackage,
                    footpadActive: footpadActive
                )
            )
        }
        state = projection.usesChargeHero ? .charging : .live
        setRideMode(vehicleKind: resolvedKind, isRefloatPackage: isRefloatPackage)
        operatingState = Self.mapProjectionLabel(projection.label)
        isParkedState = (state == .live && projection.label == .parked)
        isMovingState = state == .charging ? projection.chargeSparkActive : projection.isMoving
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
        let freshPwm = wristFrame.pwmPermille != nil
        if freshPwm {
            duty = t.pwm.map { RideUnits.permillePercentText($0.permille) + "%" }
        }
        let headroomDisplay =
            rideMode == .balance && freshPwm
            ? ride.pwmHeadroomPermille.map {
                ridePermillePercentLabel(permille: Int64($0))
            } : nil
        if let headroomDisplay {
            var scale = 1.0
            for _ in 0..<headroomDisplay.fractionDigits { scale *= 10 }
            margin = scale > 0 ? Double(headroomDisplay.scaled) / scale : 0
            marginText = headroomDisplay.text + "%"
        }
        let wristPolicy: MobileHorizonWristMarginPolicyDto =
            if let alarmThresholdPermille {
                .evaluatedAlarm(alarmThresholdPermille: alarmThresholdPermille)
            } else {
                .legacyDutyLimit(alarmLimitPercent: legacyAlarmLimitPercent)
            }
        let headroomPermille =
            (rideMode == .balance && freshPwm)
            ? ride.pwmHeadroomPermille.map { UInt16(clamping: max(0, $0)) }
            : nil
        let wristProjection = mobileResolveHorizonWristMargin(
            headroomPermille: headroomPermille,
            isStale: false,
            policy: wristPolicy
        )
        resolvedHeadroomSeverity =
            switch wristProjection.severity {
            case .healthy: .healthy
            case .caution: .caution
            case .alarm: .critical
            case .stale, .unavailable: nil
            }
        showsWarningRing = wristProjection.showsWarningRing
        if state == .live {
            footpad = Self.projectFootpad(
                t,
                vehicleKind: resolvedKind,
                now: now,
                adc1Fresh: wristFrame.footpadAdc1Fresh,
                adc2Fresh: wristFrame.footpadAdc2Fresh
            )
            isBalancing = projection.label == .balancing
            let warning = Self.resolveWarning(
                telemetry: t,
                operatingState: ride.operatingState,
                freshSpeedMmPerS: freshSpeedRaw?.value,
                headroomPermille: headroomPermille,
                marginName: marginName,
                wristProjection: wristProjection
            )
            warningTitle = warning?.title
            warningCritical = warning?.critical ?? false
        }
        expires = sent.addingTimeInterval(Double(wristFrame.validUntilEpochMs - wristFrame.nowEpochMs) / 1000)
    }

    private static func mapProjectionLabel(_ label: MobileHorizonOperatingLabelDto) -> OperatingState {
        switch label {
        case .parked: .parked
        case .charging, .batteryFull, .chargingStopped: .charging
        case .balancing, .riding, .coasting, .regen: .riding
        case .ready, .stopped, .idleDraw, .reconnecting, .signalRestored: .standing
        case .connecting, .waitingForData, .dataStale, .signalLost: .unknown
        }
    }

    private static func projectFootpad(
        _ telemetry: TelemetrySnapshot,
        vehicleKind: MobileVehicleKindDto,
        now: MonotonicMilliseconds,
        adc1Fresh: Bool,
        adc2Fresh: Bool
    ) -> Footpad? {
        let footpad = telemetry.footpad
        let contact = footpad?.contactState.map { state -> MobileFootpadContactState in
            switch state {
            case .none: .none
            case .left: .left
            case .right: .right
            case .both: .both
            }
        }
        let dto = footpad.map {
            MobileFootpadTelemetryV2Dto(
                state: $0.state,
                contactState: contact,
                adc1: $0.adc1Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: footpad?.adc1ScaleMaxMilliunits
                    )
                },
                adc2: $0.adc2Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: footpad?.adc2ScaleMaxMilliunits
                    )
                }
            )
        }
        let ridge = mobileProjectHorizonFootpadRidgeTimed(
            input: MobileHorizonFootpadRidgeInputDto(
                vehicleKind: vehicleKind,
                footpad: dto,
                contactObservedAtMs: telemetry.footpadContactObservedAt?.rawValue,
                adc1ObservedAtMs: telemetry.footpadAdc1ObservedAt?.rawValue,
                adc2ObservedAtMs: telemetry.footpadAdc2ObservedAt?.rawValue,
                nowMs: now.rawValue
            )
        )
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
            let leftSignalAvailable =
                adc1Fresh
                && footpad?.adc1Milliunits != nil
                && (footpad?.adc1ScaleMaxMilliunits ?? 0) > 0
            let rightSignalAvailable =
                adc2Fresh
                && footpad?.adc2Milliunits != nil
                && (footpad?.adc2ScaleMaxMilliunits ?? 0) > 0
            return Footpad(
                mode: .analog,
                leftContact: contactAvailable ? ridge.leftContact : nil,
                rightContact: contactAvailable ? ridge.rightContact : nil,
                leftIntensity: leftSignalAvailable
                    ? Double(ridge.leftGlowPermille) / 1000 : nil,
                rightIntensity: rightSignalAvailable
                    ? Double(ridge.rightGlowPermille) / 1000 : nil)
        }
    }

    private static func resolveWarning(
        telemetry t: TelemetrySnapshot,
        operatingState: RideOperatingState,
        freshSpeedMmPerS: Int32?,
        headroomPermille: UInt16?,
        marginName: String,
        wristProjection: MobileHorizonWristMarginProjectionDto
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
        if let stopReason = t.vescStopReason {
            switch stopReason {
            case .none: break
            case .pitch:
                if operatingState != .parked { return ("Pitch stop", true) }
            case .roll:
                if operatingState != .parked { return ("Roll stop", true) }
            case .switchHalf, .switchFull:
                if mobileRideShowsFootpadStop(
                    operatingState: operatingState.coreDto,
                    speedMmPerS: freshSpeedMmPerS
                ) {
                    return ("Footpad off", false)
                }
            case .reverse:
                if operatingState != .parked { return ("Reverse stop", false) }
            case .quickStop:
                if operatingState != .parked { return ("Quick stop", false) }
            }
        }
        guard headroomPermille != nil else { return nil }
        switch wristProjection.severity {
        case .alarm: return ("\(marginName) low", true)
        case .caution: return ("\(marginName) caution", false)
        case .healthy, .stale, .unavailable: return nil
        }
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
        private var lastRideMode: WatchSnapshot.RideMode?
        private var lastOperatingState: WatchSnapshot.OperatingState?
        private var lastRecording: Bool?
        private var lastIsParked: Bool?
        private var lastIsBalancing: Bool?
        private var lastWarningTitle: String?
        private var lastWarningCritical: Bool?
        private var lastShowsWarningRing: Bool?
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
            let sendDue = session.isReachable && now.timeIntervalSince(lastSent) >= 0.5
            // Build the frame only when a delivery can happen; changes coalesce into the next one.
            guard force || notice != nil || contextDue || sendDue else { return }
            guard var frame = snapshot() else { return }
            let changed =
                lastState != frame.state
                || lastRideMode != frame.rideMode
                || lastOperatingState != frame.operatingState
                || lastRecording != frame.recording
                || lastIsParked != frame.isParked
                || lastIsBalancing != frame.isBalancing
                || lastWarningTitle != frame.warningTitle
                || lastWarningCritical != frame.warningCritical
                || lastShowsWarningRing != frame.showsWarningRing
            guard force || notice != nil || changed || contextDue || sendDue else { return }
            do {
                let shouldUpdateContext = notice == nil && (contextDue || changed || force)
                var sent = false
                if shouldUpdateContext {
                    let encoded = try JSONEncoder().encode(frame)
                    try session.updateApplicationContext([WatchSnapshot.key: encoded])
                    lastContext = now
                    lastState = frame.state
                    lastRideMode = frame.rideMode
                    lastOperatingState = frame.operatingState
                    lastRecording = frame.recording
                    lastIsParked = frame.isParked
                    lastIsBalancing = frame.isBalancing
                    lastWarningTitle = frame.warningTitle
                    lastWarningCritical = frame.warningCritical
                    lastShowsWarningRing = frame.showsWarningRing
                    if session.isReachable {
                        Self.sendFrameData(encoded, session: session, log: log)
                        sent = true
                    }
                } else if session.isReachable {
                    frame.notice = notice
                    let encoded = try JSONEncoder().encode(frame)
                    Self.sendFrameData(encoded, session: session, log: log)
                    sent = true
                }
                if shouldUpdateContext || sent {
                    lastSent = now
                }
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
                    self.lastSent = Date()
                } else {
                    reply.handler(Data())
                }
            }
        }
    }
#endif
