import Charts
import CutoutMobile
import SwiftUI

struct BmsDetailLayout: View {
    let content: PevBmsContent
    let selectedGroupIndex: Int?
    let showGroupDetail: (Int) -> Void
    let showCellMap: () -> Void

    private var snapshot: BmsSnapshot { content.snapshot }

    private var requestedGroupIndex: Int? {
        selectedGroupIndex ?? content.selectedGroupIndex
    }

    private var selectedGroup: BmsGroupSnapshot? {
        guard let target = requestedGroupIndex else { return nil }
        return snapshot.groups.first { $0.index == target }
    }

    private var lowestGroup: BmsGroupSnapshot? {
        guard let lowestIndex = snapshot.lowestGroupIndex else { return nil }
        return snapshot.groups.first { $0.index == lowestIndex }
    }

    private var subtitleText: String {
        let cellMapLabel = localizedAppText("bms.title.cell_map")
        if let seriesCount = snapshot.topology.seriesGroupCount, seriesCount > 0 {
            return "\(seriesCount)S · \(cellMapLabel)"
        }
        return snapshot.topologyDisplayLabel
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HorizonScreenHeader(
                style: .detail(onBack: showCellMap),
                title: requestedGroupIndex.map { localizedAppText("bms.detail.group", Int64($0)) }
                    ?? localizedAppText("bms.title.cell_map"), subtitle: subtitleText
            )
            .accessibilityIdentifier("bms.detail.back")

            if let group = selectedGroup {
                VStack(spacing: 8) {
                    Text(group.label ?? localizedAppText("bms.detail.group", Int64(group.index)))
                        .font(.largeTitle.bold())
                        .accessibilityHeading(.h1)
                        .accessibilityIdentifier("bms.detail.selected-group")

                    Text("\(group.voltageMetricValue.displayText) V")
                        .font(.system(size: 44, weight: .bold, design: .default))
                        .monospacedDigit()
                        .foregroundStyle(RideHorizonTheme.ink)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityLabel(localizedAppText("bms.detail.voltage"))
                        .accessibilityValue(group.accessibilityValue)
                        .accessibilityIdentifier("bms.detail.voltage")
                }
                .frame(maxWidth: .infinity)

                VStack(spacing: 0) {
                    if let aboveLowestText = deltaAboveLowestText(for: group) {
                        detailMetricRow(
                            title: detailLocalizedFallback("bms.detail.above_lowest", fallback: "Above lowest"),
                            value: aboveLowestText,
                            identifier: "bms.detail.above_lowest"
                        )
                    }
                    if let spread = snapshot.cellDelta {
                        if deltaAboveLowestText(for: group) != nil { RideHorizonTheme.divider.frame(height: 1) }
                        detailMetricRow(
                            title: detailLocalizedFallback("bms.detail.pack_spread", fallback: "Pack spread"),
                            value: "\(spread.value) mV",
                            identifier: "bms.detail.pack_spread"
                        )
                    }
                }
                .overlay(alignment: .top) { RideHorizonTheme.divider.frame(height: 1) }
                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }

                if group.alertLevel == .critical || group.alertLevel == .warning || group.isBalancing == true
                    || group.temperature != nil || group.resistance != nil || group.recentVoltages.count > 1
                {
                    VStack(alignment: .leading, spacing: 16) {
                        if group.alertLevel == .critical || group.alertLevel == .warning {
                            Label(localizedAppText("bms.pack.cell_warning"), systemImage: "exclamationmark.triangle")
                                .foregroundStyle(RideHorizonTheme.peach)
                        }
                        if group.isBalancing == true {
                            Label(localizedAppText("bms.pack.balancing"), systemImage: "equal")
                        }
                        if group.temperature != nil {
                            BmsReadingMetric(
                                title: localizedAppText("bms.pack.temperature"),
                                value: group.temperatureMetricValue.displayText,
                                unit: RideUnits.temperatureUnit
                            )
                        }
                        if group.resistance != nil {
                            BmsReadingMetric(
                                title: localizedAppText("bms.detail.resistance"),
                                value: group.resistanceMetricValue.displayText,
                                unit: "mΩ"
                            )
                        }
                        if group.recentVoltages.count > 1 {
                            recentHistory(group)
                        }
                    }
                    .bmsPanel()
                }

                let previousGroup = snapshot.groups.last { $0.index < group.index }
                let nextGroup = snapshot.groups.first { $0.index > group.index }

                HStack(spacing: 12) {
                    HorizonSecondaryButton(localizedAppText("bms.pack.previous"), isEnabled: previousGroup != nil) {
                        if let previousGroup { showGroupDetail(previousGroup.index) }
                    }
                    .accessibilityIdentifier("bms.detail.previous")

                    HorizonSecondaryButton(localizedAppText("bms.pack.next"), isEnabled: nextGroup != nil) {
                        if let nextGroup { showGroupDetail(nextGroup.index) }
                    }
                    .accessibilityIdentifier("bms.detail.next")
                }

                HorizonPrimaryButton(
                    detailLocalizedFallback("bms.detail.see_all_groups", fallback: "See all groups"),
                    action: showCellMap
                )
                .accessibilityIdentifier("bms.detail.see_all_groups")
            } else {
                unavailableGroupState
            }
        }.horizonScreenCanvas()
    }

    private var unavailableGroupState: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text(
                    requestedGroupIndex.map { localizedAppText("bms.detail.group", Int64($0)) }
                        ?? detailLocalizedFallback("bms.detail.unavailable.title", fallback: "Group unavailable")
                )
                .font(.largeTitle.bold())
                .accessibilityHeading(.h1)
                Text(
                    detailLocalizedFallback(
                        "bms.detail.unavailable.body",
                        fallback: "This group is no longer reported in live telemetry."
                    )
                )
                .font(.subheadline)
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
            }
            .bmsPanel()
            .accessibilityIdentifier("bms.detail.unavailable")

            HorizonPrimaryButton(
                detailLocalizedFallback("bms.detail.see_all_groups", fallback: "See all groups"), action: showCellMap
            )
            .accessibilityIdentifier("bms.detail.see_all_groups")
        }
    }

    private func detailMetricRow(title: String, value: String, identifier: String) -> some View {
        HStack {
            Text(title)
                .font(.subheadline)
                .foregroundStyle(RideHorizonTheme.mutedInk)
            Spacer(minLength: 12)
            Text(value)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.peach)
                .monospacedDigit()
        }
        .frame(minHeight: 50)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }

    private func deltaAboveLowestText(for group: BmsGroupSnapshot) -> String? {
        guard let groupVoltage = group.voltage, let lowVoltage = lowestGroup?.voltage else {
            return nil
        }
        let delta = Int(groupVoltage.value) - Int(lowVoltage.value)
        return delta > 0 ? "+\(delta) mV" : "\(delta) mV"
    }

    private func recentHistory(_ group: BmsGroupSnapshot) -> some View {
        let values = group.recentVoltages.map { Double($0.value) / 1_000 }
        let low = values.min() ?? 0
        let high = values.max() ?? low
        return VStack(alignment: .leading, spacing: 14) {
            Text(localizedAppText("bms.pack.recent_history"))
                .font(.headline)
                .accessibilityHeading(.h3)
            Chart(Array(values.enumerated()), id: \.offset) { sample in
                LineMark(
                    x: .value(localizedAppText("bms.pack.sample"), sample.offset + 1),
                    y: .value("V", sample.element)
                )
                .foregroundStyle(RideHorizonTheme.peach)
                PointMark(
                    x: .value(localizedAppText("bms.pack.sample"), sample.offset + 1),
                    y: .value("V", sample.element)
                )
                .foregroundStyle(RideHorizonTheme.peach)
            }
            .chartYScale(domain: (low - 0.005)...(high + 0.005))
            .chartXAxis(.hidden)
            .frame(height: 120)
            .accessibilityLabel(localizedAppText("bms.pack.recent_history_accessibility", group.recentVoltages.count))

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 120), spacing: 16)], alignment: .leading, spacing: 16) {
                BmsReadingMetric(
                    title: localizedAppText("bms.pack.recent_range"),
                    value:
                        "\(RideUnits.decimalString(low, fractionDigits: 3))–\(RideUnits.decimalString(high, fractionDigits: 3))",
                    unit: "V"
                )
                if let latest = group.latestVoltage, latest != group.voltage {
                    BmsReadingMetric(
                        title: localizedAppText("bms.pack.latest_raw"),
                        value: RideUnits.decimalString(Double(latest.value) / 1_000, fractionDigits: 3),
                        unit: "V"
                    )
                }
            }
            Text(localizedAppText("bms.pack.stabilized_explanation"))
                .font(.caption)
                .foregroundStyle(RideHorizonTheme.mutedInk)
        }
    }
}

private func detailLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}
