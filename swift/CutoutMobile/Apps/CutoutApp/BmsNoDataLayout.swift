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
            return noDataLocalizedFallback(
                "bms.no_data.subtitle.unsupported",
                fallback: "BMS telemetry unsupported"
            )
        }
        if hasMeasuredReadings {
            return noDataLocalizedFallback("bms.unknown.subtitle", fallback: "Controller readings")
        }
        return noDataLocalizedFallback("bms.pack.waiting.title", fallback: "Waiting for pack data")
    }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 20) {
                HorizonScreenHeader(
                    style: .detail(onBack: returnToRide),
                    title: noDataLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"),
                    subtitle: subtitleText)

                if hasMeasuredReadings {
                    BmsNoDataMeasuredReadingsCard(
                        batteryPercent: presentation.controllerEstimateMetricValue,
                        packVoltage: presentation.packVoltageMetricValue,
                        rideSag: presentation.rideSagMetricValue,
                        load: presentation.loadMetricValue,
                        highestTemperature: snapshot.highestTemperature
                    )
                }

                BmsNoDataExplanationCard(availability: snapshot.availability)

                if !snapshot.faults.isEmpty {
                    BmsNoDataFaultsSection(faults: snapshot.faults)
                }

                if let returnToRide {
                    HorizonPrimaryButton(
                        noDataLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"),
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
}

private func noDataLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}
