import CutoutMobile
import SwiftUI

struct BmsNoDataMeasuredReadingsCard: View {
    let batteryPercent: PevDashboardMetricValue
    let packVoltage: PevDashboardMetricValue
    let rideSag: PevDashboardMetricValue
    let load: PevDashboardMetricValue
    let highestTemperature: Temperature?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 16) {
                if case .available(let display, _) = batteryPercent {
                    noDataMetric(
                        title: noDataCardLocalizedFallback("bms.unknown.battery", fallback: "Battery"),
                        value: "\(display)%",
                        color: RideHorizonTheme.peach
                    )
                    .accessibilityIdentifier("bms.pack.charge")
                }
                if case .available(let display, _) = packVoltage {
                    noDataMetric(
                        title: localizedAppText("bms.no_data.pack_voltage"),
                        value: "\(display) \(RideUnits.voltageUnit)",
                        color: RideHorizonTheme.ink
                    )
                    .accessibilityIdentifier("bms.pack.voltage")
                }
            }
            RideHorizonTheme.divider.frame(height: 1)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 100), spacing: 16)], alignment: .leading, spacing: 14) {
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
        }
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func noDataMetric(title: String, value: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
            Text(value).font(.title3.weight(.semibold)).foregroundStyle(color).monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(value)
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
        VStack(alignment: .leading, spacing: 10) {
            HorizonSectionLabel(
                availability == .unsupported
                    ? noDataCardLocalizedFallback("bms.unknown.heading", fallback: "Layout unknown")
                    : title)
            HorizonInfoBox(detail)
        }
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
                    .foregroundStyle(
                        fault.level == .critical
                            ? Color(red: 0xFF / 255, green: 0x7D / 255, blue: 0x74 / 255)
                            : Color(red: 0xFF / 255, green: 0xC0 / 255, blue: 0x72 / 255)
                    )
                    .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                    .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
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
