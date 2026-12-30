import CutoutMobile
import SwiftUI

struct BmsNoDataLayout: View {
    let screen: PevScreen
    let content: PevBmsContent
    let rideState: EucRideScreenState?
    let liveSnapshot: BmsSnapshot?
    var returnToRide: (() -> Void)? = nil

    private var snapshot: BmsSnapshot { content.snapshot }

    private var presentation: BmsNoDataPresentation {
        snapshot.noDataPresentation(rideState: rideState)
    }

    private var hasMeasuredReadings: Bool {
        if case .available = presentation.controllerEstimateMetricValue { return true }
        if case .available = presentation.packVoltageMetricValue { return true }
        if case .available = presentation.rideSagMetricValue { return true }
        if case .available = presentation.loadMetricValue { return true }
        if snapshot.highestTemperature != nil { return true }
        return false
    }

    private var subtitleText: String {
        if snapshot.availability == .unsupported {
            return bmsLocalizedFallback(
                "bms.no_data.subtitle.unsupported",
                fallback: "BMS telemetry unsupported"
            )
        }
        if hasMeasuredReadings {
            return bmsLocalizedFallback("bms.unknown.subtitle", fallback: "Controller readings")
        }
        return bmsLocalizedFallback("bms.pack.waiting.title", fallback: "Waiting for pack data")
    }

    private var explanationHeading: String {
        snapshot.availability == .unsupported
            ? bmsLocalizedFallback("bms.unknown.heading", fallback: "Layout unknown")
            : bmsLocalizedFallback("bms.pack.waiting.title", fallback: "Waiting for pack data")
    }

    private var explanationBody: String {
        switch snapshot.availability {
        case .unsupported:
            bmsLocalizedFallback(
                "bms.no_data.unsupported.body",
                fallback: "This controller does not report per-group cell voltages."
            )
        case .unavailable, .available:
            bmsLocalizedFallback(
                "bms.no_data.waiting.body",
                fallback: "Cell-group voltages haven't arrived from the vehicle yet."
            )
        }
    }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 20) {
                HorizonScreenHeader(
                    style: .detail(onBack: returnToRide),
                    title: bmsLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"),
                    subtitle: subtitleText)

                if hasMeasuredReadings {
                    measuredReadingsSection
                }

                VStack(alignment: .leading, spacing: 10) {
                    HorizonSectionLabel(explanationHeading)
                    HorizonInfoBox(explanationBody)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("bms.no-data.warning")

                if !snapshot.faults.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        ForEach(snapshot.faults) { fault in
                            Label(fault.label, systemImage: "exclamationmark.triangle")
                                .font(.body)
                                .foregroundStyle(
                                    fault.alertLevel == .critical ? RideHorizonTheme.coral : RideHorizonTheme.amber
                                )
                                .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                        }
                    }
                }

                if let returnToRide {
                    HorizonPrimaryButton(
                        bmsLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"),
                        action: returnToRide
                    )
                    .accessibilityIdentifier("bms.no-data.return_to_ride")
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 20)
            .padding(.bottom, 32)
        }
        .safeAreaPadding(.bottom)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
        .horizonScreenCanvas()
    }

    private var measuredReadingsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 16) {
                if case .available(let display, _) = presentation.controllerEstimateMetricValue {
                    BmsReadingMetric(
                        title: bmsLocalizedFallback("bms.unknown.battery", fallback: "Battery"),
                        value: "\(display)%",
                        unit: ""
                    )
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityIdentifier("bms.pack.charge")
                }
                if case .available(let display, _) = presentation.packVoltageMetricValue {
                    BmsReadingMetric(
                        title: localizedAppText("bms.no_data.pack_voltage"),
                        value: display,
                        unit: RideUnits.voltageUnit
                    )
                    .accessibilityIdentifier("bms.pack.voltage")
                }
            }
            if hasSecondaryReadings {
                RideHorizonTheme.divider.frame(height: 1)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 100), spacing: 16)], alignment: .leading, spacing: 14) {
                    if case .available(let display, _) = presentation.rideSagMetricValue {
                        BmsReadingMetric(
                            title: localizedAppText("bms.no_data.ride_sag"),
                            value: display,
                            unit: RideUnits.voltageUnit
                        )
                    }
                    if case .available(let display, _) = presentation.loadMetricValue {
                        BmsReadingMetric(
                            title: localizedAppText("bms.no_data.load_now"),
                            value: display,
                            unit: ""
                        )
                    }
                    if let highestTemperature = snapshot.highestTemperature {
                        BmsReadingMetric(
                            title: localizedAppText("bms.pack.temperature"),
                            value: RideUnits.temperatureText(millicelsius: highestTemperature.value, fractionDigits: 0),
                            unit: RideUnits.temperatureUnit
                        )
                    }
                }
            }
        }
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var hasSecondaryReadings: Bool {
        if case .available = presentation.rideSagMetricValue { return true }
        if case .available = presentation.loadMetricValue { return true }
        return snapshot.highestTemperature != nil
    }
}
