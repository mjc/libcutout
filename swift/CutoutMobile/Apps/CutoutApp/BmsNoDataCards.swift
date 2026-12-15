import CutoutMobile
import SwiftUI

struct BmsNoDataMeasuredReadingsCard: View {
    let batteryPercent: PevDashboardMetricValue
    let packVoltage: PevDashboardMetricValue
    let rideSag: PevDashboardMetricValue
    let load: PevDashboardMetricValue
    let highestTemperature: Temperature?

    var body: some View {
        PevDashboardGrid(adaptiveMinimumColumnWidth: 100, columnSpacing: 16, spacing: 14) {
            if case .available(let display, _) = batteryPercent {
                BmsNoDataMetric(
                    metricValue: .available(display: display, accessibility: "\(display)%"),
                    unit: "%",
                    label: noDataCardLocalizedFallback("bms.unknown.battery", fallback: "Battery")
                )
                .accessibilityIdentifier("bms.pack.charge")
            }
            if case .available = packVoltage {
                BmsNoDataMetric(
                    metricValue: packVoltage,
                    unit: RideUnits.voltageUnit,
                    label: localizedAppText("bms.no_data.pack_voltage")
                )
                .accessibilityIdentifier("bms.pack.voltage")
            }
            if case .available = rideSag {
                BmsNoDataMetric(
                    metricValue: rideSag,
                    unit: RideUnits.voltageUnit,
                    label: localizedAppText("bms.no_data.ride_sag")
                )
            }
            if case .available = load {
                BmsNoDataMetric(
                    metricValue: load,
                    unit: "",
                    label: localizedAppText("bms.no_data.load_now")
                )
            }
            if let highestTemperature {
                let text = RideUnits.temperatureText(millicelsius: highestTemperature.value, fractionDigits: 0)
                BmsNoDataMetric(
                    metricValue: .available(display: text, accessibility: text),
                    unit: RideUnits.temperatureUnit,
                    label: localizedAppText("bms.pack.temperature")
                )
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 20))
    }
}

struct BmsNoDataExplanationCard: View {
    let availability: ReadbackAvailability

    private var title: String {
        switch availability {
        case .unsupported:
            noDataCardLocalizedFallback("bms.no_data.unsupported.title", fallback: "Cell data unavailable")
        case .unavailable, .available:
            noDataCardLocalizedFallback("bms.pack.waiting.title", fallback: "Waiting for pack data")
        }
    }

    private var detail: String {
        switch availability {
        case .unsupported:
            noDataCardLocalizedFallback(
                "bms.no_data.unsupported.body",
                fallback: "This controller does not report per-group cell voltages."
            )
        case .unavailable, .available:
            noDataCardLocalizedFallback(
                "bms.no_data.waiting.body",
                fallback: "Cell-group voltages haven't arrived from the vehicle yet."
            )
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Image(systemName: availability == .unsupported ? "info.circle" : "battery.0percent")
                    .font(.headline)
                    .foregroundStyle(PevColors.yellow)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.headline)
            }
            Text(detail)
                .font(.subheadline)
                .foregroundStyle(PevColors.muted)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 20))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("bms.no-data.warning")
    }
}

struct BmsNoDataFaultsSection: View {
    let faults: [BmsFault]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(faults) { fault in
                Label(fault.label, systemImage: "exclamationmark.triangle")
                    .font(.body)
                    .foregroundStyle(fault.level == .critical ? PevColors.red : PevColors.orange)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(PevDashboardCardBackground(cornerRadius: 18))
            }
        }
    }
}

private func noDataCardLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}
