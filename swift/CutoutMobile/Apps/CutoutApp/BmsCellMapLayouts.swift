import Charts
import CutoutMobile
import SwiftUI

struct BmsPackLayout: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let snapshot: BmsSnapshot
    var rideState: EucRideScreenState? = nil
    let showGroupDetail: (Int) -> Void
    var showCellMap: (() -> Void)? = nil
    var returnToRide: (() -> Void)? = nil

    private var readings: [BmsGroupSnapshot] {
        snapshot.groups.filter { $0.voltage != nil }
    }

    private var lowest: BmsGroupSnapshot? {
        snapshot.groups.first { $0.index == snapshot.lowestGroupIndex }
    }

    private var highest: BmsGroupSnapshot? {
        snapshot.groups.first { $0.index == snapshot.highestGroupIndex }
    }

    private var seriesSubtitle: String {
        if let count = snapshot.topology.seriesGroupCount, count > 0 {
            return bmsLocalizedFallback("bms.pack.series_groups", fallback: "%lld series groups", Int64(count))
        }
        return snapshot.topologyDisplayLabel
    }

    private var hasHeroMetrics: Bool {
        snapshot.energyPercent != nil
            || snapshot.voltage != nil
            || snapshot.cellDelta != nil
            || snapshot.highestTemperature != nil
            || !snapshot.currentReadings.isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 4) {
                Text(bmsLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"))
                    .font(.largeTitle.bold())
                    .accessibilityHeading(.h1)
                Text(seriesSubtitle)
                    .font(.subheadline)
                    .foregroundStyle(PevColors.muted)
            }

            if hasHeroMetrics {
                heroPackCard
            }

            if let lowest, let highest,
                let lowVoltage = lowest.voltage, let highVoltage = highest.voltage,
                let spread = snapshot.cellDelta,
                !readings.isEmpty
            {
                groupVoltageOverviewCard(
                    lowest: lowest,
                    highest: highest,
                    low: Double(lowVoltage.value),
                    high: Double(highVoltage.value),
                    spread: spread
                )
            } else if snapshot.groups.isEmpty {
                waitingForPackDataCard
            } else {
                exploreCellMapButton
            }

            ForEach(snapshot.groups.filter { $0.alertLevel == .warning || $0.alertLevel == .critical }) { group in
                Button {
                    showGroupDetail(group.index)
                } label: {
                    Label(
                        localizedAppText("bms.pack.reading_warning", group.index),
                        systemImage: "exclamationmark.triangle"
                    )
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                }
                .foregroundStyle(group.alertLevel == .critical ? PevColors.red : PevColors.orange)
                .buttonStyle(.plain)
                .bmsPanel()
            }

            if snapshot.temperatureReadings.count > 1 {
                VStack(alignment: .leading, spacing: 14) {
                    Text(localizedAppText("bms.pack.temperatures"))
                        .font(.headline)
                        .accessibilityHeading(.h2)
                    PevDashboardGrid(adaptiveMinimumColumnWidth: 90, columnSpacing: 12, spacing: 16) {
                        // Sensor position is its identity; temperatures may repeat or change.
                        ForEach(Array(zip(1..., snapshot.temperatureReadings)), id: \.0) { sensor, temperature in
                            BmsReadingMetric(
                                title: localizedAppText("bms.pack.sensor", sensor),
                                value: RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 1),
                                unit: RideUnits.temperatureUnit
                            )
                        }
                    }
                }
                .bmsPanel()
            }

            ForEach(snapshot.faults) { fault in
                Label(fault.label, systemImage: "exclamationmark.triangle")
                    .font(.body)
                    .foregroundStyle(fault.level == .critical ? PevColors.red : PevColors.orange)
                    .bmsPanel()
            }

            if snapshot.groups.isEmpty, let returnToRide {
                Button(action: returnToRide) {
                    Text(bmsLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(.black)
                        .frame(maxWidth: .infinity, minHeight: 48)
                        .background(PevColors.yellow, in: RoundedRectangle(cornerRadius: 14))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("bms.pack.return_to_ride")
            }
        }
    }

    private var heroPackCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            if snapshot.energyPercent != nil {
                VStack(alignment: .leading, spacing: 10) {
                    Text(snapshot.energyMetricValue.displayText)
                        .font(.system(size: 44, weight: .bold, design: .rounded))
                        .monospacedDigit()
                        .accessibilityIdentifier("bms.pack.charge")
                        .accessibilityLabel(localizedAppText("bms.pack.charge"))
                        .accessibilityValue(snapshot.energyMetricValue.displayText)
                    BmsSegmentedEnergyBar(progress: snapshot.energyProgress ?? 0)
                        .accessibilityHidden(true)
                }
            }

            PevDashboardGrid(adaptiveMinimumColumnWidth: 92, columnSpacing: 16, spacing: 14) {
                if snapshot.voltage != nil {
                    BmsReadingMetric(
                        title: bmsLocalizedFallback("bms.pack.short_voltage", fallback: "Voltage"),
                        value: snapshot.voltageMetricValue.displayText,
                        unit: "V"
                    )
                    .accessibilityIdentifier("bms.pack.voltage")
                }
                if let spread = snapshot.cellDelta {
                    BmsReadingMetric(
                        title: bmsLocalizedFallback("bms.pack.spread_label", fallback: "Spread"),
                        value: String(spread.value),
                        unit: "mV"
                    )
                    .accessibilityIdentifier("bms.pack.difference")
                }
                if let temperature = snapshot.highestTemperature {
                    BmsReadingMetric(
                        title: bmsLocalizedFallback("bms.pack.short_temp", fallback: "Temp"),
                        value: RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 0),
                        unit: RideUnits.temperatureUnit
                    )
                }
                ForEach(snapshot.currentReadings, id: \.packIndex) { reading in
                    BmsReadingMetric(
                        title: reading.packIndex.map { localizedAppText("bms.pack.current.pack_\($0)") }
                            ?? localizedAppText("bms.pack.current"),
                        value: reading.current.displayText,
                        unit: ""
                    )
                }
            }
        }
        .bmsPanel()
    }

    private func groupVoltageOverviewCard(
        lowest: BmsGroupSnapshot,
        highest: BmsGroupSnapshot,
        low: Double,
        high: Double,
        spread: VoltageDelta
    ) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(bmsLocalizedFallback("bms.pack.group_voltage", fallback: "Group voltage"))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(PevColors.yellow)

            Chart(readings) { group in
                if let voltage = group.voltage {
                    BarMark(
                        x: .value(localizedAppText("bms.pack.reading_axis"), group.index),
                        yStart: .value("V", (low - 5) / 1_000),
                        yEnd: .value("V", Double(voltage.value) / 1_000)
                    )
                    .foregroundStyle(barColor(for: group, lowestIndex: lowest.index))
                    .cornerRadius(2)
                }
            }
            .chartYScale(domain: (low - 5) / 1_000...(high + 5) / 1_000)
            .chartYAxis(.hidden)
            .chartXAxis(.hidden)
            .frame(height: 92)
            .accessibilityLabel(localizedAppText("bms.pack.chart"))

            VStack(spacing: 0) {
                extremeRow(
                    lowest,
                    badgeTitle: localizedAppText("bms.pack.lowest"),
                    symbolName: "arrow.down.circle.fill",
                    accent: PevColors.orange,
                    identifier: "bms.pack.lowest"
                )
                Divider()
                extremeRow(
                    highest,
                    badgeTitle: localizedAppText("bms.pack.highest"),
                    symbolName: "arrow.up.circle.fill",
                    accent: PevColors.green,
                    identifier: "bms.pack.highest"
                )
            }

            if showCellMap != nil {
                exploreCellMapButton
            }
        }
        .bmsPanel()
    }

    private func barColor(for group: BmsGroupSnapshot, lowestIndex: Int) -> Color {
        if group.alertLevel == .critical { return PevColors.red }
        if group.index == lowestIndex || group.alertLevel == .warning { return PevColors.orange }
        return PevColors.teal
    }

    private func extremeRow(
        _ group: BmsGroupSnapshot,
        badgeTitle: String,
        symbolName: String,
        accent: Color,
        identifier: String
    ) -> some View {
        Button {
            showGroupDetail(group.index)
        } label: {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    extremeLabel(group: group, badgeTitle: badgeTitle, symbolName: symbolName, accent: accent)
                    Spacer(minLength: 8)
                    Text("\(group.voltageMetricValue.displayText) V")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(PevColors.yellow)
                        .monospacedDigit()
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(PevColors.muted)
                        .accessibilityHidden(true)
                }
                VStack(alignment: .leading, spacing: 4) {
                    extremeLabel(group: group, badgeTitle: badgeTitle, symbolName: symbolName, accent: accent)
                    Text("\(group.voltageMetricValue.displayText) V")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(PevColors.yellow)
                        .monospacedDigit()
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
        .accessibilityHint(localizedAppText("bms.pack.open_reading", group.index))
    }

    private func extremeLabel(
        group: BmsGroupSnapshot,
        badgeTitle: String,
        symbolName: String,
        accent: Color
    ) -> some View {
        HStack(spacing: 6) {
            Image(systemName: symbolName)
                .foregroundStyle(accent)
                .accessibilityHidden(true)
            Text(
                bmsLocalizedFallback(
                    "bms.pack.extreme_group",
                    fallback: "%@ · Group %lld",
                    badgeTitle,
                    Int64(group.index)
                )
            )
            .font(.subheadline.weight(.medium))
        }
    }

    @ViewBuilder
    private var exploreCellMapButton: some View {
        if let showCellMap {
            Button(action: showCellMap) {
                Text(bmsLocalizedFallback("bms.pack.explore_cell_map", fallback: "Explore cell map"))
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.black)
                    .frame(maxWidth: .infinity, minHeight: 48)
                    .background(PevColors.yellow, in: RoundedRectangle(cornerRadius: 14))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("bms.pack.explore_cell_map")
        }
    }

    private var waitingForPackDataCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(bmsLocalizedFallback("bms.pack.waiting.title", fallback: "Waiting for pack data"))
                .font(.headline)
            Text(
                bmsLocalizedFallback(
                    "bms.pack.waiting.body",
                    fallback: "Cell group readings will appear here once the BMS reports them."
                )
            )
            .font(.subheadline)
            .foregroundStyle(PevColors.muted)
            .fixedSize(horizontal: false, vertical: true)
        }
        .bmsPanel()
        .accessibilityIdentifier("bms.pack.waiting")
    }
}

struct BmsUnknownTopologyLayout: View {
    let snapshot: BmsSnapshot
    var rideState: EucRideScreenState? = nil
    var returnToRide: (() -> Void)? = nil

    private var presentation: BmsNoDataPresentation {
        snapshot.noDataPresentation(rideState: rideState)
    }

    private var reportedGroupCount: Int {
        snapshot.observedGroupCount ?? snapshot.groups.count
    }

    private var hasControllerReadings: Bool {
        if case .available = presentation.controllerEstimateMetricValue { return true }
        if case .available = presentation.packVoltageMetricValue { return true }
        if snapshot.highestTemperature != nil { return true }
        return false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 4) {
                Text(bmsLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"))
                    .font(.largeTitle.bold())
                    .accessibilityHeading(.h1)
                Text(bmsLocalizedFallback("bms.unknown.subtitle", fallback: "Controller readings"))
                    .font(.subheadline)
                    .foregroundStyle(PevColors.muted)
            }

            if hasControllerReadings {
                PevDashboardGrid(adaptiveMinimumColumnWidth: 110, columnSpacing: 16, spacing: 14) {
                    if case .available(let display, _) = presentation.controllerEstimateMetricValue {
                        BmsReadingMetric(
                            title: bmsLocalizedFallback("bms.unknown.battery", fallback: "Battery"),
                            value: display,
                            unit: "%"
                        )
                        .accessibilityIdentifier("bms.pack.charge")
                    }
                    if case .available(let display, _) = presentation.packVoltageMetricValue {
                        BmsReadingMetric(
                            title: bmsLocalizedFallback("bms.pack.short_voltage", fallback: "Voltage"),
                            value: display,
                            unit: RideUnits.voltageUnit
                        )
                        .accessibilityIdentifier("bms.pack.voltage")
                    }
                    if let temperature = snapshot.highestTemperature {
                        BmsReadingMetric(
                            title: bmsLocalizedFallback("bms.pack.short_temp", fallback: "Temp"),
                            value: RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 0),
                            unit: RideUnits.temperatureUnit
                        )
                    }
                }
                .bmsPanel()
            }

            VStack(alignment: .leading, spacing: 10) {
                Text(bmsLocalizedFallback("bms.unknown.heading", fallback: "Layout unknown"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(PevColors.orange)

                Text(
                    reportedGroupCount > 0
                        ? bmsLocalizedFallback(
                            "bms.unknown.explanation_with_count",
                            fallback: "%lld groups reported. The pack layout is unknown, so there's no cell map.",
                            Int64(reportedGroupCount)
                        )
                        : bmsLocalizedFallback(
                            "bms.unknown.explanation",
                            fallback: "The pack layout is unknown, so there's no cell map."
                        )
                )
                .font(.subheadline)
                .foregroundStyle(PevColors.primaryText)
                .fixedSize(horizontal: false, vertical: true)
                .bmsPanel()
                .accessibilityIdentifier("bms.unknown.explanation")
            }

            ForEach(snapshot.faults) { fault in
                Label(fault.label, systemImage: "exclamationmark.triangle")
                    .font(.body)
                    .foregroundStyle(fault.level == .critical ? PevColors.red : PevColors.orange)
                    .bmsPanel()
            }

            if let returnToRide {
                Button(action: returnToRide) {
                    Text(bmsLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(.black)
                        .frame(maxWidth: .infinity, minHeight: 48)
                        .background(PevColors.yellow, in: RoundedRectangle(cornerRadius: 14))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("bms.unknown.return_to_ride")
            }
        }
    }
}

struct BmsCellMapLayout: View {
    let snapshot: BmsSnapshot
    let showGroupDetail: (Int) -> Void
    var showOverview: (() -> Void)? = nil

    @State private var readingQuery = ""
    @FocusState private var searchFocused: Bool

    private enum CellMapSlot: Identifiable {
        case reported(BmsGroupSnapshot)
        case missing(index: Int)

        var id: Int {
            switch self {
            case .reported(let group): group.index
            case .missing(let index): index
            }
        }

        var packNumber: Int? {
            if case .reported(let group) = self { return group.packNumber }
            return nil
        }
    }

    private var slots: [CellMapSlot] {
        var byIndex = [Int: BmsGroupSnapshot]()
        for group in snapshot.groups where byIndex[group.index] == nil {
            byIndex[group.index] = group
        }

        if let seriesCount = snapshot.topology.seriesGroupCount, seriesCount > 0 {
            let usesZeroBase = byIndex[0] != nil && byIndex[seriesCount] == nil
            let start = usesZeroBase ? 0 : 1
            let expectedRange = start..<(start + seriesCount)
            var result: [CellMapSlot] = expectedRange.map { index in
                if let group = byIndex[index] {
                    .reported(group)
                } else {
                    .missing(index: index)
                }
            }
            let extraIndices = byIndex.keys.filter { !expectedRange.contains($0) }.sorted()
            for index in extraIndices {
                if let group = byIndex[index] {
                    result.append(.reported(group))
                }
            }
            return result
        }

        return snapshot.groups
            .sorted { $0.index < $1.index }
            .map { .reported($0) }
    }

    private var filteredSlots: [CellMapSlot] {
        let trimmed = readingQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return slots }
        return slots.filter { slot in
            if String(slot.id).contains(trimmed) { return true }
            if case .reported(let group) = slot {
                return group.label?.localizedCaseInsensitiveContains(trimmed) == true
            }
            return false
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let showOverview {
                Button(action: showOverview) {
                    Label(
                        bmsLocalizedFallback("bms.cell_map.back_to_pack", fallback: "Battery pack"),
                        systemImage: "chevron.left"
                    )
                    .font(.body.weight(.semibold))
                    .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("bms.cell_map.back")
            }

            VStack(alignment: .leading, spacing: 4) {
                Text(localizedAppText("bms.title.cell_map"))
                    .font(.largeTitle.bold())
                    .accessibilityHeading(.h1)
                Text(bmsLocalizedFallback("bms.cell_map.subtitle", fallback: "Tap a group to inspect its voltage."))
                    .font(.subheadline)
                    .foregroundStyle(PevColors.muted)
            }

            if slots.count > 24 {
                TextField(localizedAppText("bms.pack.find_reading"), text: $readingQuery)
                    .textFieldStyle(.roundedBorder)
                    .focused($searchFocused)
                    .onSubmit { searchFocused = false }
                    .accessibilityIdentifier("bms.pack.search")
            }

            if filteredSlots.isEmpty && !readingQuery.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text(bmsLocalizedFallback("bms.cell_map.no_match", fallback: "No matching groups"))
                        .font(.headline)
                    Button(bmsLocalizedFallback("controls.search.clear", fallback: "Clear search")) {
                        readingQuery = ""
                    }
                    .buttonStyle(.bordered)
                }
                .bmsPanel()
            } else {
                cellGrid
            }

            VStack(alignment: .leading, spacing: 8) {
                Text(bmsLocalizedFallback("bms.cell_map.legend", fallback: "Group number · Volts"))
                    .font(.caption)
                    .foregroundStyle(PevColors.muted)
                if let spread = snapshot.cellDelta {
                    HStack {
                        Text(bmsLocalizedFallback("bms.pack.spread_label", fallback: "Spread"))
                            .font(.subheadline)
                        Spacer()
                        Text("\(spread.value) mV")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(PevColors.yellow)
                            .monospacedDigit()
                    }
                    .accessibilityIdentifier("bms.pack.difference")
                }
            }
        }
    }

    @ViewBuilder
    private var cellGrid: some View {
        let packNumbers = Set(filteredSlots.compactMap(\.packNumber))
        if packNumbers.count > 1 {
            let grouped = Dictionary(grouping: filteredSlots) { $0.packNumber ?? 0 }
                .sorted { $0.key < $1.key }
            VStack(alignment: .leading, spacing: 18) {
                ForEach(grouped, id: \.key) { packNumber, packSlots in
                    if packNumber > 0 {
                        Text(localizedAppText("bms.pack.pack_number", packNumber))
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(PevColors.muted)
                    }
                    slotGrid(packSlots)
                }
            }
        } else {
            slotGrid(filteredSlots)
        }
    }

    private func slotGrid(_ slots: [CellMapSlot]) -> some View {
        PevDashboardGrid(
            adaptiveMinimumColumnWidth: 66,
            accessibilityMinimumColumnWidth: 160,
            columnSpacing: 8,
            spacing: 8
        ) {
            ForEach(slots) { slot in
                switch slot {
                case .reported(let group):
                    BmsHorizonCellTile(
                        group: group,
                        isLowest: group.index == snapshot.lowestGroupIndex,
                        isHighest: group.index == snapshot.highestGroupIndex
                    ) {
                        showGroupDetail(group.index)
                    }
                case .missing(let index):
                    BmsMissingCellTile(index: index)
                }
            }
        }
    }
}

private struct BmsHorizonCellTile: View {
    @ScaledMetric(relativeTo: .caption) private var minimumHeight = 62.0

    let group: BmsGroupSnapshot
    let isLowest: Bool
    let isHighest: Bool
    let action: () -> Void

    private var hasVoltage: Bool { group.voltage != nil }

    private var barColor: Color {
        if !hasVoltage { return PevColors.muted.opacity(0.35) }
        if group.alertLevel == .critical { return PevColors.red }
        if isLowest || group.alertLevel == .warning { return PevColors.orange }
        return PevColors.teal
    }

    private var strokeColor: Color {
        switch group.alertLevel {
        case .critical: PevColors.warningStroke
        case .warning: PevColors.orange
        case .nominal, .unknown:
            isLowest ? PevColors.orange.opacity(0.6) : PevColors.muted.opacity(0.22)
        }
    }

    var body: some View {
        Button(action: action) {
            VStack(spacing: 4) {
                HStack(spacing: 3) {
                    if let pack = group.packNumber, let reading = group.packReadingIndex {
                        Text("P\(pack)·\(reading)")
                    } else {
                        Text(group.index, format: .number)
                    }
                    if isLowest {
                        Label(
                            bmsLocalizedFallback("bms.cell_map.badge.low", fallback: "Low"),
                            systemImage: "arrow.down"
                        )
                        .labelStyle(.iconOnly)
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(PevColors.orange)
                    } else if isHighest {
                        Label(
                            bmsLocalizedFallback("bms.cell_map.badge.high", fallback: "High"),
                            systemImage: "arrow.up"
                        )
                        .labelStyle(.iconOnly)
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(PevColors.green)
                    }
                    if !hasVoltage {
                        Image(systemName: "questionmark.circle")
                            .font(.caption2)
                            .foregroundStyle(PevColors.muted)
                            .accessibilityHidden(true)
                    } else {
                        BmsAlertIndicator(alertLevel: group.alertLevel)
                    }
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(PevColors.primaryText)

                Text(hasVoltage ? group.voltageMetricValue.displayText : "—")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(hasVoltage ? PevColors.muted : PevColors.muted.opacity(0.8))
                    .monospacedDigit()

                if isLowest {
                    Text(bmsLocalizedFallback("bms.cell_map.badge.low", fallback: "Low"))
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(PevColors.orange)
                } else if isHighest {
                    Text(bmsLocalizedFallback("bms.cell_map.badge.high", fallback: "High"))
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(PevColors.green)
                } else if !hasVoltage {
                    Text(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
                        .font(.caption2)
                        .foregroundStyle(PevColors.muted)
                }

                RoundedRectangle(cornerRadius: 2)
                    .fill(barColor)
                    .frame(height: 3)
                    .padding(.horizontal, 6)
                    .padding(.top, 2)
                    .accessibilityHidden(true)
            }
            .padding(.vertical, 6)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, minHeight: minimumHeight)
            .background(
                PevDashboardCardBackground(
                    cornerRadius: 10,
                    stroke: strokeColor,
                    lineWidth: isLowest || group.alertLevel != .nominal ? 1.3 : 1,
                    dashPattern: hasVoltage ? [] : [4, 3]
                )
            )
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(group.accessibilityLabel)
        .accessibilityValue(tileAccessibilityValue)
        .accessibilityHint(group.detailSelectionAccessibilityHint)
        .accessibilityIdentifier("bms.group.\(group.index)")
    }

    private var tileAccessibilityValue: String {
        var parts = [group.accessibilityValue]
        if isLowest {
            parts.append(localizedAppText("bms.pack.lowest"))
        } else if isHighest {
            parts.append(localizedAppText("bms.pack.highest"))
        }
        return pevDashboardAccessibilityValue(parts)
    }
}

private struct BmsMissingCellTile: View {
    @ScaledMetric(relativeTo: .caption) private var minimumHeight = 62.0
    let index: Int

    var body: some View {
        VStack(spacing: 4) {
            HStack(spacing: 3) {
                Text(index, format: .number)
                Image(systemName: "questionmark.circle")
                    .font(.caption2)
                    .accessibilityHidden(true)
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(PevColors.muted)

            Text("—")
                .font(.caption.weight(.medium))
                .foregroundStyle(PevColors.muted)
                .monospacedDigit()

            Text(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
                .font(.caption2)
                .foregroundStyle(PevColors.muted)

            RoundedRectangle(cornerRadius: 2)
                .fill(PevColors.muted.opacity(0.2))
                .frame(height: 3)
                .padding(.horizontal, 6)
                .padding(.top, 2)
                .accessibilityHidden(true)
        }
        .padding(.vertical, 6)
        .padding(.horizontal, 4)
        .frame(maxWidth: .infinity, minHeight: minimumHeight)
        .background(
            PevDashboardCardBackground(
                cornerRadius: 10,
                fill: PevColors.disabledFill,
                stroke: PevColors.muted.opacity(0.35),
                lineWidth: 1,
                dashPattern: [4, 3]
            )
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(pevLocalizedText("bms.accessibility.group", Int64(index)))
        .accessibilityValue(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
        .accessibilityIdentifier("bms.group.missing.\(index)")
    }
}

private struct BmsSegmentedEnergyBar: View {
    let progress: Double
    private let segmentCount = 28

    var body: some View {
        let clamped = min(max(progress, 0), 1)
        let filledCount = Int((clamped * Double(segmentCount)).rounded())
        HStack(spacing: 3) {
            ForEach(0..<segmentCount, id: \.self) { index in
                RoundedRectangle(cornerRadius: 2)
                    .fill(index < filledCount ? PevColors.yellow : PevColors.muted.opacity(0.22))
                    .frame(height: 22)
            }
        }
    }
}

struct BmsReadingMetric: View {
    let title: String
    let value: String
    let unit: String

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.subheadline).foregroundStyle(.secondary)
            Text(unit.isEmpty ? value : "\(value) \(unit)")
                .font(.title3.weight(.semibold))
                .monospacedDigit()
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(unit.isEmpty ? value : "\(value) \(unit)")
    }
}

extension View {
    func bmsPanel() -> some View {
        padding(18)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(PevDashboardCardBackground(cornerRadius: 20))
    }
}

private func bmsLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}
