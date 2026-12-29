import CutoutMobile
import CutoutMobileFFI
import Foundation

func liveSafetyBars(for state: EucRideScreenState) -> [PevSafetyBar] {
    guard let telemetry = state.telemetry else { return [] }
    return telemetry.riderDashboardProjection.safetyMetrics.map(liveSafetyBar)
}

private func liveSafetyBar(_ descriptor: RiderSafetyMetricDescriptor) -> PevSafetyBar {
    switch descriptor {
    case .pwmHeadroom(let value):
        let metricValue: PevDashboardMetricValue
        let progress: Double?
        switch value {
        case .available(let permille):
            let text = percentageString(fromPermille: permille)
            metricValue = .available(display: text, accessibility: text)
            progress = Double(permille) / 1_000
        case .notApplicable:
            let text = localizedAppText("metric.availability.not_applicable")
            metricValue = .status(display: text, accessibility: text)
            progress = nil
        case .unavailable:
            metricValue = .unavailable
            progress = nil
        }
        return PevSafetyBar(
            id: .pwmHeadroom,
            label: localizedAppText("ride.safety.pwm_headroom"),
            metricValue: metricValue,
            progress: progress,
            accent: .yellow
        )
    }
}

func liveDashboardTiles(from state: EucRideScreenState, telemetry: TelemetrySnapshot) -> [PevDashboardTile] {
    telemetry.riderDashboardProjection.dashboardMetrics.map {
        liveDashboardTile(from: $0, state: state, telemetry: telemetry)
    }
}

private func liveDashboardTile(
    from descriptor: RiderDashboardMetricDescriptor,
    state: EucRideScreenState,
    telemetry: TelemetrySnapshot
) -> PevDashboardTile {
    switch descriptor {
    case .batteryLevel(let reading):
        let text = reading.map { RideUnits.percentText($0.value.value) }
        return PevDashboardTile(
            kind: .batteryLevel,
            label: localizedAppText("ride.metric.battery"),
            metricValue: text.map { .available(display: $0, accessibility: $0) } ?? .unavailable,
            unit: RideUnits.percentUnit,
            detail: "",
            accent: .green
        )
    case .chargeEstimate:
        return chargeEstimateTile(from: state)
    case .packVoltage(let voltage):
        return PevDashboardTile(
            kind: .packVoltage,
            label: localizedAppText("ride.metric.pack"),
            metricValue: voltageMetricValue(voltage),
            unit: RideUnits.voltageUnit,
            detail: livePackVoltageDetail(telemetry.packVoltageDetail),
            accent: .cyan
        )
    case .power(let power, let source):
        return livePowerTile(power: power, source: source, flow: telemetry.powerFlow)
    case .thermal(let readback):
        return PevDashboardTile(
            kind: .thermal,
            label: localizedAppText("ride.metric.thermal"),
            metricValue: thermalMetricValue(readback),
            unit: RideUnits.temperatureUnit,
            detail: liveThermalDetail(readback: readback),
            accent: .green
        )
    case .limpHomeRange(let distance):
        let text = RideUnits.distanceText(
            millimetres: distance.value,
            unit: RideUnits.distanceUnit(forSpeedUnit: state.speedUnit),
            fractionDigits: 1
        )
        return PevDashboardTile(
            kind: .limpHomeRange,
            label: localizedAppText("ride.metric.limp_home"),
            metricValue: .available(display: text, accessibility: text),
            unit: RideUnits.distanceUnit(forSpeedUnit: state.speedUnit),
            detail: localizedAppText("ride.detail.estimated"),
            accent: .cyan
        )
    }
}

private func voltageMetricValue(_ voltage: Voltage?) -> PevDashboardMetricValue {
    guard let voltage else { return .unavailable }
    let text = RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1)
    return .available(display: text, accessibility: text)
}

private func thermalMetricValue(_ readback: RiderThermalReadback?) -> PevDashboardMetricValue {
    guard let readback else { return .unavailable }
    let text = RideUnits.temperatureText(millicelsius: readback.maximum.value, fractionDigits: 0)
    return .available(display: text, accessibility: text)
}

func vescDebugTiles(_ snapshot: VescRideSnapshot) -> [PevDashboardTile] {
    [
        PevDashboardTile(
            kind: .dutyCycle, label: localizedAppText("vesc.debug.metric.duty"),
            metricValue: snapshot.dutyCycleMetricValue, unit: RideUnits.percentUnit,
            detail: localizedAppText("vesc.debug.detail.motor_duty"), accent: .orange),
        PevDashboardTile(
            kind: .headroom, label: localizedAppText("vesc.debug.metric.headroom"),
            metricValue: snapshot.dutyHeadroomMetricValue, unit: RideUnits.percentUnit,
            detail: localizedAppText("vesc.debug.detail.remaining_duty"), accent: .yellow),
        PevDashboardTile(
            kind: .boardAngle, label: localizedAppText("vesc.debug.metric.board"),
            metricValue: snapshot.boardAngleMetricValue, unit: RideUnits.angleUnit,
            detail: localizedAppText("vesc.debug.detail.balance", snapshot.balanceAngleMetricValue.accessibilityText),
            accent: .cyan),
        PevDashboardTile(
            kind: .controller, label: localizedAppText("vesc.debug.metric.controller"),
            metricValue: snapshot.controllerTemperatureMetricValue, unit: RideUnits.temperatureUnit,
            detail: localizedAppText(
                "vesc.debug.detail.motor_temperature", snapshot.motorTemperatureMetricValue.accessibilityText),
            accent: .green),
    ]
}

func vescDebugRows(_ snapshot: VescRideSnapshot?, phase: SessionConnectionPhase, notificationCount: UInt64)
    -> [RideKeyValueRow]
{
    guard let snapshot else {
        return [
            RideKeyValueRow(
                id: "phase", label: localizedAppText("vesc.debug.row.session"),
                metricValue: .status(display: phase.displayText, accessibility: phase.displayText))
        ]
    }
    let phaseText = phase.displayText
    let protocolText = vescDebugProtocolText(snapshot.application)
    let stateText = vescOperatingStateText(snapshot)
    let notificationText = notificationCount.formatted()
    var rows = [
        RideKeyValueRow(
            id: "phase", label: localizedAppText("vesc.debug.row.session"),
            metricValue: .status(display: phaseText, accessibility: phaseText)),
        RideKeyValueRow(
            id: "protocol", label: localizedAppText("vesc.debug.row.protocol"),
            metricValue: .status(display: protocolText, accessibility: protocolText)),
        RideKeyValueRow(
            id: "state", label: localizedAppText("vesc.debug.row.state"),
            metricValue: .status(display: stateText, accessibility: stateText)),
        RideKeyValueRow(
            id: "notifications", label: localizedAppText("vesc.debug.row.notifications"),
            metricValue: .status(display: notificationText, accessibility: notificationText)),
        RideKeyValueRow(
            id: "voltage", label: localizedAppText("vesc.debug.row.pack_voltage"),
            metricValue: vescDebugMetricValue(snapshot.batteryVoltageMetricValue, format: "vesc.debug.value.voltage")),
        RideKeyValueRow(
            id: "battery-current", label: localizedAppText("vesc.debug.row.battery_current"),
            metricValue: snapshot.batteryCurrentMetricValue),
        RideKeyValueRow(
            id: "motor-current", label: localizedAppText("vesc.debug.row.motor_current"),
            metricValue: vescDebugMetricValue(snapshot.motorCurrentMetricValue, format: "vesc.debug.value.current")),
    ]
    if mobileRideSupportsFootpad(
        vehicleKind: snapshot.vehicleKind,
        isRefloatPackage: snapshot.application == .refloat || snapshot.application == .float
    ) {
        rows.append(
            RideKeyValueRow(
                id: "footpad", label: localizedAppText("vesc.debug.row.footpad"),
                metricValue: snapshot.footpadMetricValue))
    }
    return rows
}

func vescMotorConfigurationRows(_ configuration: MobileVescMotorConfigurationDto?) -> [RideKeyValueRow] {
    guard let configuration else { return [] }
    var rows = [RideKeyValueRow]()
    if configuration.configuredCapacityMah != nil || configuration.ratedPackEnergyWh != nil {
        var values = [String]()
        if let capacity = configuration.configuredCapacityMah {
            values.append("\(rideDecimalText(Double(capacity) / 1_000)) Ah")
        }
        if let energy = configuration.ratedPackEnergyWh {
            values.append("\(energy) Wh")
        }
        rows.append(
            RideKeyValueRow(
                id: "configured-pack-capacity",
                label: localizedAppText("vesc.configuration.mc.si_battery_ah"),
                metricValue: .status(
                    display: values.joined(separator: " · "), accessibility: values.joined(separator: ", "))
            ))
    }
    if let series = configuration.seriesCells {
        let value = "\(series)S"
        rows.append(
            RideKeyValueRow(
                id: "configured-pack-series",
                label: localizedAppText("vesc.configuration.mc.si_battery_cells"),
                metricValue: .status(display: value, accessibility: value)
            ))
    }
    let chemistryKey: String? =
        switch configuration.batteryType {
        case .liIon: "vesc.configuration.choice.mc.si_battery_type.0"
        case .liIron: "vesc.configuration.choice.mc.si_battery_type.1"
        case .leadAcid: "vesc.configuration.choice.mc.si_battery_type.2"
        case .other: nil
        }
    if let chemistryKey {
        let value = localizedAppText(chemistryKey)
        rows.append(
            RideKeyValueRow(
                id: "configured-pack-chemistry",
                label: localizedAppText("vesc.configuration.mc.si_battery_type"),
                metricValue: .status(display: value, accessibility: value)
            ))
    }
    if let diameter = configuration.wheelDiameterMicrometres {
        let value = "\(rideDecimalText(Double(diameter) / 1_000)) mm"
        rows.append(
            RideKeyValueRow(
                id: "configured-wheel-diameter",
                label: localizedAppText("vesc.drivetrain.wheel_diameter"),
                metricValue: .status(display: value, accessibility: value)
            ))
    }
    if let poles = configuration.motorPoles {
        let value = String(poles)
        rows.append(
            RideKeyValueRow(
                id: "configured-motor-poles",
                label: localizedAppText("vesc.configuration.mc.si_motor_poles"),
                metricValue: .status(display: value, accessibility: value)
            ))
    }
    if let ratio = configuration.gearRatioMilli {
        let value = rideDecimalText(Double(ratio) / 1_000)
        rows.append(
            RideKeyValueRow(
                id: "configured-gear-ratio",
                label: localizedAppText("vesc.configuration.mc.si_gear_ratio"),
                metricValue: .status(display: value, accessibility: value)
            ))
    }
    return rows
}

private func rideDecimalText(_ value: Double) -> String {
    value.formatted(.number.grouping(.never).precision(.fractionLength(0...3)))
}

private func vescDebugMetricValue(_ metricValue: PevDashboardMetricValue, format key: String) -> PevDashboardMetricValue
{
    switch metricValue {
    case .available(let display, let accessibility):
        .available(display: localizedAppText(key, display), accessibility: localizedAppText(key, accessibility))
    case .status:
        metricValue
    case .unavailable:
        .unavailable
    }
}

func vescDebugProtocolText(_ application: VescApplication) -> String {
    switch application {
    case .refloat: localizedAppText("vesc.debug.protocol.refloat")
    case .float: localizedAppText("vesc.debug.protocol.float")
    case .pending: localizedAppText("device.type.discovery_pending")
    case .absent: localizedAppText("vesc.debug.protocol.generic")
    }
}

func vescOperatingStateText(_ snapshot: VescRideSnapshot) -> String {
    switch snapshot.operatingState {
    case .parked: localizedAppText("vesc.debug.state.parked")
    case .standing: localizedAppText("vesc.debug.state.standing")
    case .riding: localizedAppText("vesc.debug.state.riding")
    case .charging: localizedAppText("vesc.debug.state.charging")
    case .unknown: localizedAppText("vesc.debug.state.unknown")
    }
}

func vescVehicleKindText(_ vehicleKind: VehicleKind) -> String {
    switch vehicleKind {
    case .onewheel: localizedAppText("vesc.vehicle.float")
    case .ebike: localizedAppText("vesc.vehicle.bike")
    case .eskate: localizedAppText("vesc.vehicle.skateboard")
    case .electricUnicycle: localizedAppText("vesc.vehicle.electric_unicycle")
    case .scooter: localizedAppText("device.type.scooter")
    case .emoto: localizedAppText("device.type.emoto")
    case .unknown: localizedAppText("vesc.vehicle.unknown")
    }
}

func vescRideSubtitle(_ snapshot: VescRideSnapshot) -> String {
    switch snapshot.operatingMode {
    case .darkride: return localizedAppText("vesc.mode.darkride")
    case .handtest: return localizedAppText("vesc.mode.handtest")
    case .flywheel: return localizedAppText("vesc.mode.flywheel")
    case .normal, .unknown: break
    }
    if case .unknown = snapshot.operatingState { return vescVehicleKindText(snapshot.vehicleKind) }
    return vescOperatingStateText(snapshot)
}

func livePackVoltageDetail(_ detail: TelemetryPackVoltageDetail) -> String {
    switch detail {
    case .unavailable: ""
    case .voltageSag(let sag): voltageSagDetail(sag.detailReadback)
    case .sagUnavailable: ""
    }
}

func chargeEstimateTile(from state: EucRideScreenState) -> PevDashboardTile {
    let presentation = state.chargeEstimate.dashboardPresentation
    let hasDuration =
        state.chargeEstimate.kind == .available
        || state.chargeEstimate.kind == .collectingSamples
    let metricValue: PevDashboardMetricValue
    switch state.chargeEstimate.kind {
    case .full, .balancing, .available, .collectingSamples:
        metricValue = presentation.metricValue
    case .unavailable, .stale, .failed:
        let charging = pevLocalizedText("euc.status.charging")
        metricValue = .status(display: charging, accessibility: charging)
    }
    return PevDashboardTile(
        kind: .chargeEstimate,
        label: hasDuration ? localizedAppText("ride.metric.charge") : pevLocalizedText("euc.status.charging"),
        metricValue: metricValue,
        unit: "",
        detail: state.chargeEstimate.kind == .available ? localizedAppText("ride.detail.estimated") : "",
        accent: .green)
}

func voltageSagDetail(_ readback: ChargeVoltageSagReadback) -> String {
    localizedAppText(
        "ride.sag.detail", readback.voltage)
}

private func livePowerTile(
    power: Power?,
    source: RiderPowerSource?,
    flow: PowerFlowDirection?
) -> PevDashboardTile {
    let metricValue: PevDashboardMetricValue
    let fallback: String
    if let power, let source {
        let text = RideUnits.powerText(
            milliwatts: power.value,
            fractionDigits: abs(power.value) < 1_000_000 ? 2 : 1
        )
        metricValue = .available(display: text, accessibility: text)
        fallback =
            switch source {
            case .calculatedPackCurrent, .calculated, .reported: ""
            case .estimated: localizedAppText("ride.detail.estimated")
            }
    } else {
        metricValue = .unavailable
        fallback = ""
    }
    return PevDashboardTile(
        kind: .power,
        label: localizedAppText("ride.metric.power"),
        metricValue: metricValue,
        unit: RideUnits.powerUnit,
        detail: powerFlowDetail(flow, fallback: fallback),
        accent: .yellow
    )
}

func powerFlowDetail(_ direction: PowerFlowDirection?, fallback: String) -> String {
    switch direction {
    case .discharge: localizedAppText("telemetry.power_flow.discharge")
    case .zero: localizedAppText("telemetry.power_flow.zero")
    case .charging: localizedAppText("telemetry.power_flow.charging")
    case .regeneration: localizedAppText("telemetry.power_flow.regeneration")
    case .unknown, nil: fallback
    }
}

private func liveThermalDetail(readback: RiderThermalReadback?) -> String {
    let unit = RideUnits.temperatureUnit
    guard let readback else { return "" }
    let controller = readback.controller.map {
        RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 0)
    }
    let motor = readback.motor.map {
        RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 0)
    }
    let battery = readback.battery.map {
        RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 0)
    }
    switch (controller, motor, battery) {
    case (.some(let controller), .some(let motor), .some(let battery)):
        return localizedAppText("ride.thermal.all", controller, unit, motor, unit, battery, unit)
    case (.some(let controller), .some(let motor), nil):
        return localizedAppText("ride.thermal.controller_motor", controller, unit, motor, unit)
    case (.some(let controller), nil, .some(let battery)):
        return localizedAppText("ride.thermal.controller_battery", controller, unit, battery, unit)
    case (nil, .some(let motor), .some(let battery)):
        return localizedAppText("ride.thermal.motor_battery", motor, unit, battery, unit)
    case (.some(let controller), nil, nil):
        return localizedAppText("ride.thermal.controller", controller, unit)
    case (nil, .some(let motor), nil):
        return localizedAppText("ride.thermal.motor", motor, unit)
    case (nil, nil, .some(let battery)):
        return localizedAppText("ride.thermal.battery", battery, unit)
    case (nil, nil, nil):
        return ""
    }
}

func percentageString<T: BinaryInteger>(fromPercent percent: T) -> String {
    localizedAppText("ride.value.percent", RideUnits.percentText(percent))
}

func percentageString<T: BinaryInteger>(fromPermille permille: T) -> String {
    localizedAppText("ride.value.percent", RideUnits.permillePercentText(permille))
}
