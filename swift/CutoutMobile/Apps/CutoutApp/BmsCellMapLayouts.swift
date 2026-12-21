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
            HorizonScreenHeader(
                style: .detail(onBack: returnToRide),
                title: bmsLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"), subtitle: seriesSubtitle
            )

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
                .foregroundStyle(RideHorizonTheme.peach)
                .buttonStyle(.plain)
                .bmsPanel()
            }

            if snapshot.temperatureReadings.count > 1 {
                VStack(alignment: .leading, spacing: 14) {
                    Text(localizedAppText("bms.pack.temperatures"))
                        .font(.headline)
                        .accessibilityHeading(.h2)
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 90), spacing: 12)], alignment: .leading, spacing: 16
                    ) {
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
                    .foregroundStyle(RideHorizonTheme.peach)
                    .bmsPanel()
            }

            if snapshot.groups.isEmpty, let returnToRide {
                Button(action: returnToRide) {
                    Text(bmsLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.bannerInk)
                        .frame(maxWidth: .infinity, minHeight: 48)
                        .background(RideHorizonTheme.peach, in: RoundedRectangle(cornerRadius: 14))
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
                        .font(.system(size: 44, weight: .bold, design: .default))
                        .monospacedDigit()
                        .foregroundStyle(RideHorizonTheme.ink)
                        .accessibilityIdentifier("bms.pack.charge")
                        .accessibilityLabel(localizedAppText("bms.pack.charge"))
                        .accessibilityValue(snapshot.energyMetricValue.displayText)
                    BmsSegmentedEnergyBar(progress: snapshot.energyProgress ?? 0)
                        .accessibilityHidden(true)
                }
            }

            HStack(alignment: .top, spacing: 16) {
                if snapshot.voltage != nil {
                    packMetric(
                        title: bmsLocalizedFallback("bms.pack.short_voltage", fallback: "Voltage"),
                        value: "\(snapshot.voltageMetricValue.displayText) V",
                        color: RideHorizonTheme.peach,
                        identifier: "bms.pack.voltage"
                    )
                }
                if let spread = snapshot.cellDelta {
                    packMetric(
                        title: bmsLocalizedFallback("bms.pack.spread_label", fallback: "Spread"),
                        value: "\(spread.value) mV",
                        color: RideHorizonTheme.ink,
                        identifier: "bms.pack.difference"
                    )
                }
                if let temperature = snapshot.highestTemperature {
                    packMetric(
                        title: bmsLocalizedFallback("bms.pack.short_temp", fallback: "Temp"),
                        value: RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 0)
                            + RideUnits.temperatureUnit,
                        color: RideHorizonTheme.ink
                    )
                }
            }
            if !snapshot.currentReadings.isEmpty {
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
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }

    private func packMetric(title: String, value: String, color: Color, identifier: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
            Text(value).font(.title3.weight(.semibold)).foregroundStyle(color).monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(value)
        .modifier(OptionalAccessibilityIdentifier(identifier: identifier))
    }

    private func groupVoltageOverviewCard(
        lowest: BmsGroupSnapshot,
        highest: BmsGroupSnapshot,
        low: Double,
        high: Double,
        spread: VoltageDelta
    ) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HorizonSectionLabel(bmsLocalizedFallback("bms.pack.group_voltage", fallback: "Group voltage"))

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
                    identifier: "bms.pack.lowest",
                    showsDivider: true
                )
                extremeRow(
                    highest,
                    badgeTitle: localizedAppText("bms.pack.highest"),
                    identifier: "bms.pack.highest",
                    showsDivider: false
                )
            }

            if showCellMap != nil {
                exploreCellMapButton
            }
        }
    }

    private func barColor(for group: BmsGroupSnapshot, lowestIndex: Int) -> Color {
        if group.alertLevel == .critical {
            return Color(red: 0xFF / 255, green: 0x7D / 255, blue: 0x74 / 255)
        }
        if group.index == lowestIndex || group.alertLevel == .warning {
            return RideHorizonTheme.peach
        }
        return RideHorizonTheme.mint
    }

    private func extremeRow(
        _ group: BmsGroupSnapshot,
        badgeTitle: String,
        identifier: String,
        showsDivider: Bool
    ) -> some View {
        Button {
            showGroupDetail(group.index)
        } label: {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    Text("\(badgeTitle) · Group \(group.index)")
                        .font(.body.weight(.medium))
                        .foregroundStyle(RideHorizonTheme.ink)
                    Spacer(minLength: 8)
                    Text("\(group.voltageMetricValue.displayText) V")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .monospacedDigit()
                }
                VStack(alignment: .leading, spacing: 4) {
                    Text("\(badgeTitle) · Group \(group.index)")
                        .font(.body.weight(.medium))
                        .foregroundStyle(RideHorizonTheme.ink)
                    Text("\(group.voltageMetricValue.displayText) V")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .monospacedDigit()
                }
            }
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .overlay(alignment: .bottom) {
                if showsDivider { RideHorizonTheme.divider.frame(height: 1) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
        .accessibilityHint(localizedAppText("bms.pack.open_reading", group.index))
    }

    @ViewBuilder
    private var exploreCellMapButton: some View {
        if let showCellMap {
            HorizonPrimaryButton(
                bmsLocalizedFallback("bms.pack.explore_cell_map", fallback: "Explore cell map"), action: showCellMap
            )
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
            .foregroundStyle(RideHorizonTheme.mutedInk)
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
            HorizonScreenHeader(
                style: .detail(onBack: returnToRide),
                title: bmsLocalizedFallback("bms.pack.screen_title", fallback: "Battery pack"),
                subtitle: bmsLocalizedFallback("bms.unknown.subtitle", fallback: "Controller readings"))

            if hasControllerReadings {
                HStack(alignment: .top, spacing: 16) {
                    if case .available(let display, _) = presentation.controllerEstimateMetricValue {
                        unknownMetric(
                            title: bmsLocalizedFallback("bms.unknown.battery", fallback: "Battery"),
                            value: "\(display)%", color: RideHorizonTheme.peach, identifier: "bms.pack.charge")
                    }
                    if case .available(let display, _) = presentation.packVoltageMetricValue {
                        unknownMetric(
                            title: bmsLocalizedFallback("bms.pack.short_voltage", fallback: "Voltage"),
                            value: "\(display) \(RideUnits.voltageUnit)", color: RideHorizonTheme.ink,
                            identifier: "bms.pack.voltage")
                    }
                }
                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
            }
            if let temperature = snapshot.highestTemperature {
                BmsReadingMetric(
                    title: bmsLocalizedFallback("bms.pack.short_temp", fallback: "Temp"),
                    value: RideUnits.temperatureText(millicelsius: temperature.value, fractionDigits: 0),
                    unit: RideUnits.temperatureUnit
                )
            }

            VStack(alignment: .leading, spacing: 10) {
                HorizonSectionLabel(bmsLocalizedFallback("bms.unknown.heading", fallback: "Layout unknown"))

                HorizonInfoBox(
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
                .accessibilityIdentifier("bms.unknown.explanation")
            }

            ForEach(snapshot.faults) { fault in
                Label(fault.label, systemImage: "exclamationmark.triangle")
                    .font(.body)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .bmsPanel()
            }

            if let returnToRide {
                HorizonPrimaryButton(
                    bmsLocalizedFallback("bms.action.return_to_ride", fallback: "Return to Ride"), action: returnToRide
                )
                .accessibilityIdentifier("bms.unknown.return_to_ride")
            }
        }
    }

    private func unknownMetric(title: String, value: String, color: Color, identifier: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
            Text(value).font(.title3.weight(.semibold)).foregroundStyle(color).monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(value)
        .accessibilityIdentifier(identifier)
    }
}

struct BmsCellMapLayout: View {
    let snapshot: BmsSnapshot
    @Binding var query: String
    var selectedGroupIndex: Int? = nil
    let showGroupDetail: (Int) -> Void
    var showOverview: (() -> Void)? = nil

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
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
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
            HorizonScreenHeader(
                style: .detail(onBack: showOverview), title: localizedAppText("bms.title.cell_map"),
                subtitle: bmsLocalizedFallback("bms.cell_map.subtitle", fallback: "Tap a group to inspect its voltage.")
            )
            .accessibilityIdentifier("bms.cell_map.back")

            if slots.count > 24 {
                TextField(localizedAppText("bms.pack.find_reading"), text: $query)
                    .textFieldStyle(HorizonTextFieldStyle())
                    .focused($searchFocused)
                    .onSubmit { searchFocused = false }
                    .accessibilityIdentifier("bms.pack.search")
            }

            if filteredSlots.isEmpty && !query.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text(bmsLocalizedFallback("bms.cell_map.no_match", fallback: "No matching groups"))
                        .font(.headline)
                    HorizonSecondaryButton(
                        bmsLocalizedFallback("controls.search.clear", fallback: "Clear search")
                    ) {
                        query = ""
                    }
                }
                .bmsPanel()
            } else {
                cellGrid
            }

            VStack(alignment: .leading, spacing: 8) {
                Text(bmsLocalizedFallback("bms.cell_map.legend", fallback: "Group number · Volts"))
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                if let spread = snapshot.cellDelta {
                    HStack {
                        Text(bmsLocalizedFallback("bms.pack.spread_label", fallback: "Spread"))
                            .font(.subheadline)
                        Spacer()
                        Text("\(spread.value) mV")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.peach)
                            .monospacedDigit()
                    }
                    .accessibilityIdentifier("bms.pack.difference")
                    .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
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
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                    slotGrid(packSlots)
                }
            }
        } else {
            slotGrid(filteredSlots)
        }
    }

    private func slotGrid(_ slots: [CellMapSlot]) -> some View {
        LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(minimum: 0), spacing: 4), count: 5), alignment: .leading,
            spacing: 4
        ) {
            ForEach(slots) { slot in
                switch slot {
                case .reported(let group):
                    BmsHorizonCellTile(
                        group: group,
                        isLowest: group.index == snapshot.lowestGroupIndex,
                        isHighest: group.index == snapshot.highestGroupIndex,
                        isSelected: group.index == selectedGroupIndex
                    ) {
                        showGroupDetail(group.index)
                    }
                    .id("bms.group.\(group.index)")
                case .missing(let index):
                    BmsMissingCellTile(index: index)
                        .id("bms.group.missing.\(index)")
                }
            }
        }
    }
}

private struct BmsHorizonCellTile: View {
    @ScaledMetric(relativeTo: .caption) private var minimumHeight = 46.0

    let group: BmsGroupSnapshot
    let isLowest: Bool
    let isHighest: Bool
    let isSelected: Bool
    let action: () -> Void

    private var hasVoltage: Bool { group.voltage != nil }

    private var extremeBadge: (text: String, symbol: String)? {
        guard hasVoltage, isLowest != isHighest else { return nil }
        if isLowest {
            return (bmsLocalizedFallback("bms.cell_map.badge.low", fallback: "Low"), "arrow.down")
        }
        return (bmsLocalizedFallback("bms.cell_map.badge.high", fallback: "High"), "arrow.up")
    }

    private var barColor: Color {
        if !hasVoltage { return RideHorizonTheme.inputBorder.opacity(0.5) }
        if group.alertLevel == .critical {
            return RideHorizonTheme.coral
        }
        if isLowest || group.alertLevel == .warning {
            return RideHorizonTheme.peach
        }
        return RideHorizonTheme.mint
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
                    if !hasVoltage {
                        Image(systemName: "questionmark.circle")
                            .font(.caption2)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .accessibilityHidden(true)
                    } else {
                        BmsAlertIndicator(alertLevel: group.alertLevel)
                    }
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.ink)

                Text(hasVoltage ? group.voltageMetricValue.displayText : "—")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(hasVoltage ? RideHorizonTheme.ink : RideHorizonTheme.mutedInk)
                    .monospacedDigit()

                if !hasVoltage {
                    Text(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
                        .font(.caption2)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                } else if let extremeBadge {
                    HStack(spacing: 2) {
                        Image(systemName: extremeBadge.symbol)
                        Text(extremeBadge.text)
                    }
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(isLowest ? RideHorizonTheme.peach : RideHorizonTheme.mint)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                    .accessibilityHidden(true)
                }

                RoundedRectangle(cornerRadius: 2)
                    .fill(barColor)
                    .frame(height: 3)
                    .accessibilityHidden(true)
            }
            .padding(.top, 6)
            .padding(.horizontal, 5)
            .frame(maxWidth: .infinity, minHeight: minimumHeight, alignment: .bottom)
            .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10).stroke(
                    isSelected
                        ? RideHorizonTheme.peach
                        : Color(red: 0x2F / 255, green: 0x27 / 255, blue: 0x3B / 255),
                    lineWidth: isSelected ? 2 : 1))
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(group.accessibilityLabel)
        .accessibilityValue(tileAccessibilityValue)
        .accessibilityHint(group.detailSelectionAccessibilityHint)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityIdentifier("bms.group.\(group.index)")
    }

    private var tileAccessibilityValue: String {
        var parts = [group.accessibilityValue]
        if isLowest {
            parts.append(localizedAppText("bms.pack.lowest"))
        } else if isHighest {
            parts.append(localizedAppText("bms.pack.highest"))
        }
        return parts.joined(separator: ", ")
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
            .foregroundStyle(RideHorizonTheme.mutedInk)

            Text("—")
                .font(.caption.weight(.medium))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .monospacedDigit()

            Text(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
                .font(.caption2)
                .foregroundStyle(RideHorizonTheme.mutedInk)

            RoundedRectangle(cornerRadius: 2)
                .fill(RideHorizonTheme.inputBorder)
                .frame(height: 3)
                .padding(.horizontal, 6)
                .padding(.top, 2)
                .accessibilityHidden(true)
        }
        .padding(.vertical, 6)
        .padding(.horizontal, 4)
        .frame(maxWidth: .infinity, minHeight: minimumHeight)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(RideHorizonTheme.segmentedTrack)
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(RideHorizonTheme.inputFill, lineWidth: 1))
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(pevLocalizedText("bms.accessibility.group", Int64(index)))
        .accessibilityValue(bmsLocalizedFallback("bms.cell_map.badge.missing", fallback: "Missing"))
        .accessibilityIdentifier("bms.group.missing.\(index)")
    }
}

private struct BmsSegmentedEnergyBar: View {
    let progress: Double
    private let segmentCount = 32

    var body: some View {
        let clamped = min(max(progress, 0), 1)
        let filledCount = Int((clamped * Double(segmentCount)).rounded())
        HStack(spacing: 3) {
            ForEach(0..<segmentCount, id: \.self) { index in
                RoundedRectangle(cornerRadius: 2)
                    .fill(
                        index < filledCount
                            ? RideHorizonTheme.peach : Color(red: 0x3B / 255, green: 0x31 / 255, blue: 0x47 / 255)
                    )
                    .frame(height: 34)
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
        padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }
}

func bmsLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}

private struct OptionalAccessibilityIdentifier: ViewModifier {
    let identifier: String?

    @ViewBuilder
    func body(content: Content) -> some View {
        if let identifier {
            content.accessibilityIdentifier(identifier)
        } else {
            content
        }
    }
}
