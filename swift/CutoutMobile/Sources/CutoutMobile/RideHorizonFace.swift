import CutoutMobileFFI
import Foundation
import SwiftUI

/// Portrait layout anchors follow the 390 x 814 Horizon reference, whose ride content
/// ends at y=722 before the host-owned tab divider.
struct HorizonPortraitLayout: Sendable {
    enum ColumnAlignment: Equatable {
        case leading
        case center
        case trailing

        var horizontal: HorizontalAlignment {
            switch self {
            case .leading: .leading
            case .center: .center
            case .trailing: .trailing
            }
        }

        var frame: Alignment {
            switch self {
            case .leading: .leading
            case .center: .center
            case .trailing: .trailing
            }
        }

        var bottomFrame: Alignment {
            switch self {
            case .leading: .bottomLeading
            case .center: .bottom
            case .trailing: .bottomTrailing
            }
        }
    }

    enum SummaryValueFlow: Equatable {
        case inline
        case stacked
    }

    static let referenceWidth: CGFloat = 390
    static let referenceContentHeight: CGFloat = 722
    static let referenceScenicHeight: CGFloat = 470
    static let referenceLowerHeight: CGFloat = 252
    static let balanceSummaryX: [CGFloat] = [53, 143, 239, 332]
    static let driveSummaryX: [CGFloat] = [24, 141, 366]

    struct PortraitMetrics: Sendable {
        let width: CGFloat
        let scenicHeight: CGFloat
        let lowerHeight: CGFloat
        let widthScale: CGFloat
        let scenicScaleY: CGFloat
        let lowerScaleY: CGFloat
        let heroScale: CGFloat
        let lowerFontScale: CGFloat

        func x(_ referenceX: CGFloat) -> CGFloat {
            referenceX * widthScale
        }

        func scenicY(_ referenceY: CGFloat) -> CGFloat {
            referenceY * scenicScaleY
        }

        func lowerY(_ referenceSvgY: CGFloat) -> CGFloat {
            (referenceSvgY - HorizonPortraitLayout.referenceScenicHeight) * lowerScaleY
        }
    }

    let compact: Bool
    let scale: CGFloat
    let scenicHeight: CGFloat
    let usesLargeTextReflow: Bool

    init(visibleHeight: CGFloat, dynamicTypeSize: DynamicTypeSize = .large) {
        compact = visibleHeight < 680
        usesLargeTextReflow = Self.usesLargeTextReflow(for: dynamicTypeSize)
        scale = max(0.55, visibleHeight / Self.referenceContentHeight)
        let summaryClearance =
            visibleHeight >= 680 && visibleHeight < Self.referenceContentHeight
            ? (Self.referenceContentHeight - visibleHeight) * 0.36
            : 0
        scenicHeight = (Self.referenceScenicHeight * scale - summaryClearance).rounded()
    }

    func portraitMetrics(width: CGFloat, visibleHeight: CGFloat) -> PortraitMetrics {
        let safeWidth = max(1, width)
        let lowerHeight = max(0, visibleHeight - scenicHeight)
        let widthScale = safeWidth / Self.referenceWidth
        let scenicScaleY = scenicHeight / Self.referenceScenicHeight
        let lowerScaleY = min(1.0, max(0.52, lowerHeight / Self.referenceLowerHeight))
        let heroScale = min(widthScale, scenicScaleY)
        let lowerFontScale = min(widthScale, lowerScaleY)
        return PortraitMetrics(
            width: safeWidth,
            scenicHeight: scenicHeight,
            lowerHeight: lowerHeight,
            widthScale: widthScale,
            scenicScaleY: scenicScaleY,
            lowerScaleY: lowerScaleY,
            heroScale: heroScale,
            lowerFontScale: lowerFontScale
        )
    }

    static func summaryMetricColumnCount(for dynamicTypeSize: DynamicTypeSize) -> Int {
        dynamicTypeSize.isAccessibilitySize ? 1 : 2
    }

    static func usesLargeTextReflow(for dynamicTypeSize: DynamicTypeSize) -> Bool {
        dynamicTypeSize == .xxLarge || dynamicTypeSize == .xxxLarge || dynamicTypeSize.isAccessibilitySize
    }

    static func primaryTrailingColumnAlignment(for dynamicTypeSize: DynamicTypeSize) -> ColumnAlignment {
        usesLargeTextReflow(for: dynamicTypeSize) ? .leading : .trailing
    }

    static func summaryMetricAlignment(
        mode: MobileHorizonRideModeDto,
        index: Int,
        dynamicTypeSize: DynamicTypeSize
    ) -> ColumnAlignment {
        if usesLargeTextReflow(for: dynamicTypeSize) { return .leading }
        if mode == .balance { return .center }
        if index == 0 { return .leading }
        return index == 2 ? .trailing : .center
    }

    static func summaryValueFlow(for dynamicTypeSize: DynamicTypeSize) -> SummaryValueFlow {
        usesLargeTextReflow(for: dynamicTypeSize) ? .stacked : .inline
    }

    static func primaryLabelRowHeight(
        for dynamicTypeSize: DynamicTypeSize,
        scaledLabelSize: CGFloat,
        compact: Bool
    ) -> CGFloat {
        usesLargeTextReflow(for: dynamicTypeSize) ? ceil(scaledLabelSize * 2.6) : (compact ? 18 : 22)
    }

    static func primaryValueRowHeight(
        for dynamicTypeSize: DynamicTypeSize,
        scaledValueSize: CGFloat,
        scaledUnitSize: CGFloat,
        includesUnit: Bool,
        compact: Bool
    ) -> CGFloat {
        usesLargeTextReflow(for: dynamicTypeSize)
            ? ceil((scaledValueSize + (includesUnit ? scaledUnitSize : 0)) * 1.3)
            : (compact ? 46 : 58)
    }
}

/// Resolves Horizon connection condition from a structured `MobileHorizonConnectionStateDto`.
public func resolveHorizonConnectionCondition(
    state: MobileHorizonConnectionStateDto
) -> MobileHorizonConnectionConditionDto {
    mobileResolveHorizonConnectionCondition(state: state)
}

/// Builds a Rust operating-state input from Swift `CutoutMobile` telemetry models.
public func makeHorizonOperatingInput(
    condition: MobileHorizonConnectionConditionDto,
    vehicleKind: MobileVehicleKindDto,
    operatingState: RideOperatingState?,
    chargeMode: ChargeMode?,
    speedMmPerS: UInt32?,
    powerMilliwatts: Int64?,
    batteryPercent: UInt8?,
    isRefloatPackage: Bool,
    footpadActive: Bool
) -> MobileHorizonOperatingInputDto {
    let ffiOperating: CutoutMobileFFI.RideOperatingState? = operatingState.map {
        switch $0 {
        case .unknown: .unknown
        case .parked: .parked
        case .standing: .standing
        case .riding: .riding
        case .charging: .charging
        }
    }
    let ffiCharge = chargeMode?.mobileValue
    return MobileHorizonOperatingInputDto(
        condition: condition,
        vehicleKind: vehicleKind,
        operatingState: ffiOperating,
        chargeMode: ffiCharge,
        speedMmPerS: speedMmPerS,
        powerMilliwatts: powerMilliwatts,
        batteryPercent: batteryPercent,
        isRefloatPackage: isRefloatPackage,
        footpadActive: footpadActive
    )
}

/// Builds a Rust operating-state input by resolving `connectionState` via Rust.
public func makeHorizonOperatingInput(
    connectionState: MobileHorizonConnectionStateDto,
    vehicleKind: MobileVehicleKindDto,
    operatingState: RideOperatingState?,
    chargeMode: ChargeMode?,
    speedMmPerS: UInt32?,
    powerMilliwatts: Int64?,
    batteryPercent: UInt8?,
    isRefloatPackage: Bool,
    footpadActive: Bool
) -> MobileHorizonOperatingInputDto {
    makeHorizonOperatingInput(
        condition: mobileResolveHorizonConnectionCondition(state: connectionState),
        vehicleKind: vehicleKind,
        operatingState: operatingState,
        chargeMode: chargeMode,
        speedMmPerS: speedMmPerS,
        powerMilliwatts: powerMilliwatts,
        batteryPercent: batteryPercent,
        isRefloatPackage: isRefloatPackage,
        footpadActive: footpadActive
    )
}

extension TelemetryPowerPresentation {
    /// FFI source for the selected signed power, or nil when no power is available.
    fileprivate var horizonPowerSource: MobileRiderPowerSourceDto? {
        switch self {
        case .calculatedPackCurrent: .calculatedPackCurrent
        case .reported: .reported
        case .calculated: .calculated
        case .estimated: .estimated
        case .unavailable: nil
        }
    }
}

/// Full Horizon Ride cockpit screen composition shared by EUC, VESC/Refloat, and Demo.
///
/// Rendering order matches `horizon-drive.html`: backdrop and integrated footpad ridges sit
/// behind the top bar, hero readout, status/context pill, and instruments; a single full-viewport
/// warning wash and optional border wrap the whole frame across portrait, compact, and landscape.
public struct RideHorizonCockpitView<TopBar: View, Footer: View>: View {
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.horizonHostOwnsWarningEdge) private var hostOwnsWarningEdge
    @ScaledMetric(relativeTo: .body) private var horizonInstrumentLabelSize: CGFloat = 16
    @ScaledMetric(relativeTo: .largeTitle) private var horizonInstrumentValueSize: CGFloat = 51
    @ScaledMetric(relativeTo: .title) private var horizonInstrumentUnitSize: CGFloat = 18
    @ScaledMetric(relativeTo: .body) private var horizonInstrumentCaptionSize: CGFloat = 14
    @ScaledMetric(relativeTo: .body) private var horizonMetricLabelSize: CGFloat = 15
    @ScaledMetric(relativeTo: .title) private var horizonMetricValueSize: CGFloat = 28
    @ScaledMetric(relativeTo: .body) private var horizonMetricUnitSize: CGFloat = 14

    let heroSpeed: RideCockpitHeroSpeed
    let vehicleKind: MobileVehicleKindDto
    let rideLayoutProjection: MobileHorizonRideLayoutProjectionDto?
    let vehicleContext: String?
    let speedActionTitle: String?
    let onSpeedAction: (() -> Void)?
    let powerMilliwatts: Int64?
    let telemetry: TelemetrySnapshot?
    let now: MonotonicMilliseconds?
    let speedMmPerS: UInt32?
    let isCharging: Bool
    let projection: MobileHeadroomTraceProjectionDto
    let isStale: Bool
    let warningTitle: String?
    let headroomLabel: String
    let headroomAccessibilityValue: String
    let headroomAccessibilityIdentifier: String
    let batteryPercent: Int?
    let isBatteryEstimated: Bool
    let packVoltageText: String?
    let cellSpreadMillivolts: Int32?
    let batteryAccessibilityIdentifier: String
    let tripMetric: RideHorizonSummaryMetric
    let powerMetric: RideHorizonSummaryMetric
    let temperatureMetric: RideHorizonSummaryMetric
    let hasThermalWarning: Bool
    let additionalTiles: [RideCockpitTileReading]
    let showSessionStrip: Bool
    let showEstimatedRange: Bool
    let rideDistanceMillimetres: UInt64?
    let sessionPeaks: MobileRideSessionPeaksDto
    let useMetricUnits: Bool
    let footpad: FootpadTelemetry?
    let scenePreferences: MobileHorizonScenePreferencesDto
    let efficiencyProjection: MobileRideEfficiencyProjectionDto?
    let rangeLearningEligible: Bool
    let showsFootpads: Bool
    let operatingProjection: MobileHorizonOperatingProjectionDto?
    let chargePowerWattsText: String?
    let tilesAccessibilityIdentifier: String?
    let sessionStripAccessibilityIdentifier: String?
    let onOpenReadings: (() -> Void)?
    let topBar: TopBar
    let footer: Footer
    let hasFooter: Bool
    @State private var restoredBannerLifecycle = RideHorizonRestoredBannerLifecycle()

    private var usesLargeTextReflow: Bool {
        HorizonPortraitLayout.usesLargeTextReflow(for: dynamicTypeSize)
    }

    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        rideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = nil,
        vehicleContext: String? = nil,
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        telemetry: TelemetrySnapshot? = nil,
        now: MonotonicMilliseconds? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        rangeLearningEligible: Bool = false,
        projection: MobileHeadroomTraceProjectionDto,
        isStale: Bool,
        warningTitle: String?,
        headroomLabel: String,
        headroomAccessibilityValue: String,
        headroomAccessibilityIdentifier: String = "euc.ride.headroom",
        batteryPercent: Int?,
        isBatteryEstimated: Bool,
        packVoltageText: String?,
        cellSpreadMillivolts: Int32?,
        batteryAccessibilityIdentifier: String = "ride.readings.open",
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        temperatureMetric: RideHorizonSummaryMetric,
        hasThermalWarning: Bool = false,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        showEstimatedRange: Bool = true,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        useMetricUnits: Bool = false,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        operatingProjection: MobileHorizonOperatingProjectionDto? = nil,
        chargePowerWattsText: String? = nil,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar,
        @ViewBuilder footer: () -> Footer
    ) {
        self.heroSpeed = heroSpeed
        self.vehicleKind = vehicleKind
        self.rideLayoutProjection = rideLayoutProjection
        self.vehicleContext = vehicleContext
        self.speedActionTitle = speedActionTitle
        self.onSpeedAction = onSpeedAction
        self.powerMilliwatts = powerMilliwatts
        self.telemetry = telemetry
        self.now = now
        self.speedMmPerS = speedMmPerS
        self.isCharging = isCharging
        self.scenePreferences = scenePreferences
        self.efficiencyProjection = efficiencyProjection
        self.rangeLearningEligible = rangeLearningEligible
        self.projection = projection
        self.isStale = isStale
        self.warningTitle = warningTitle
        self.headroomLabel = headroomLabel
        self.headroomAccessibilityValue = headroomAccessibilityValue
        self.headroomAccessibilityIdentifier = headroomAccessibilityIdentifier
        self.batteryPercent = batteryPercent
        self.isBatteryEstimated = isBatteryEstimated
        self.packVoltageText = packVoltageText
        self.cellSpreadMillivolts = cellSpreadMillivolts
        self.batteryAccessibilityIdentifier = batteryAccessibilityIdentifier
        self.tripMetric = tripMetric
        self.powerMetric = powerMetric
        self.temperatureMetric = temperatureMetric
        self.hasThermalWarning = hasThermalWarning
        self.additionalTiles = additionalTiles
        self.showSessionStrip = showSessionStrip
        self.showEstimatedRange = showEstimatedRange
        self.rideDistanceMillimetres = rideDistanceMillimetres
        self.sessionPeaks = sessionPeaks
        self.useMetricUnits = useMetricUnits
        self.footpad = footpad
        self.showsFootpads = showsFootpads
        self.operatingProjection = operatingProjection
        self.chargePowerWattsText = chargePowerWattsText
        self.tilesAccessibilityIdentifier = tilesAccessibilityIdentifier
        self.sessionStripAccessibilityIdentifier = sessionStripAccessibilityIdentifier
        self.onOpenReadings = onOpenReadings
        self.topBar = topBar()
        self.footer = footer()
        self.hasFooter = Footer.self != EmptyView.self
    }

    var rideLayout: MobileHorizonRideLayoutProjectionDto {
        rideLayoutProjection
            ?? mobileResolveHorizonRideLayout(
                input: MobileHorizonRideLayoutInputDto(
                    connectionGeneration: 0,
                    vehicleKind: vehicleKind,
                    isRefloatPackage: false,
                    speedAvailable: !heroSpeed.isUnavailableOrStale,
                    batteryAvailable: batteryPercent != nil,
                    headroomAvailable: projection.latestHeadroomPermille != nil && !projection.isStale,
                    powerAvailable: powerMilliwatts != nil || telemetry?.powerPresentation.power != nil,
                    footpadAvailable: footpad != nil
                )
            )
    }

    var rideMode: MobileHorizonRideModeDto {
        rideLayout.mode
    }

    var isOperatingMissing: Bool {
        operatingProjection?.isMissing ?? false
    }

    /// Common session/telemetry freshness, decoupled from headroom trace staleness so a stale
    /// headroom trace never erases fresh battery, charging, or Drive power readings.
    var commonStale: Bool {
        isStale || isOperatingMissing
    }

    /// Headroom trace freshness, scoped to Balance headroom readouts and presentation-derived severity.
    var headroomStale: Bool {
        commonStale || projection.isStale
    }

    var activeBatteryPercent: Int? {
        commonStale || !rideLayout.batteryAvailable ? nil : batteryPercent.map { max(0, min(100, $0)) }
    }

    var activePowerMilliwatts: Int64? {
        commonStale || !rideLayout.showsPowerFlow || !rideLayout.powerAvailable ? nil : powerMilliwatts
    }

    /// Typed input for Rust's signed power-flow projection.
    func powerFlowInput(activeCharging: Bool) -> MobileHorizonPowerFlowInputDto {
        let resolvedNow = now ?? telemetry?.at ?? MonotonicMilliseconds(0)
        guard let telemetry else {
            let hasPower = activePowerMilliwatts != nil
            return MobileHorizonPowerFlowInputDto(
                powerMilliwatts: activePowerMilliwatts,
                powerSource: hasPower ? .reported : nil,
                powerDomain: .unknown,
                powerObservedAtMs: hasPower ? resolvedNow.rawValue : nil,
                reportedPowerFallbackMilliwatts: nil,
                reportedPowerFallbackObservedAtMs: nil,
                batteryCurrent: nil,
                batteryCurrentObservedAtMs: nil,
                voltageObservedAtMs: nil,
                operatingState: activeCharging ? .charging : .unknown,
                speedMmPerS: commonStale ? nil : speedMmPerS,
                speedObservedAtMs: nil,
                nowMs: resolvedNow.rawValue
            )
        }
        let presentation = telemetry.powerPresentation
        let isLive = !commonStale && rideLayout.showsPowerFlow
        let telemetrySpeed = telemetry.speed.map { $0.value.magnitude }
        return MobileHorizonPowerFlowInputDto(
            powerMilliwatts: isLive ? presentation.power?.value : nil,
            powerSource: isLive ? presentation.horizonPowerSource : nil,
            powerDomain: telemetry.powerDomain,
            powerObservedAtMs: isLive ? telemetry.powerObservedAt?.rawValue : nil,
            reportedPowerFallbackMilliwatts: isLive && telemetry.powerDomain == .batteryPack
                ? telemetry.reportedPowerFallback?.value : nil,
            reportedPowerFallbackObservedAtMs: isLive
                && telemetry.powerDomain == .batteryPack
                ? telemetry.reportedPowerFallbackObservedAt?.rawValue : nil,
            batteryCurrent: isLive ? telemetry.batteryCurrent : nil,
            batteryCurrentObservedAtMs: isLive ? telemetry.batteryCurrentObservedAt?.rawValue : nil,
            voltageObservedAtMs: isLive ? telemetry.voltageObservedAt?.rawValue : nil,
            operatingState: activeCharging ? .charging : telemetry.operatingState,
            speedMmPerS: isLive ? (telemetrySpeed ?? speedMmPerS) : nil,
            speedObservedAtMs: isLive && telemetrySpeed != nil ? telemetry.speedObservedAt?.rawValue : nil,
            nowMs: resolvedNow.rawValue
        )
    }

    var activeHeadroomPermille: Int? {
        guard rideLayout.allowsHeadroomWarnings, rideLayout.headroomAvailable, !headroomStale else { return nil }
        return projection.latestHeadroomPermille.map(Int.init)
    }

    static func resolveStatusState(
        mode: MobileHorizonRideModeDto,
        commonStale: Bool,
        headroomStale: Bool,
        warningTitle: String?,
        warningSeverity: MobileHorizonWarningSeverityDto? = nil,
        headroomPermille: Int?,
        trend: MobileHeadroomTrendDto,
        alarmThresholdPermille: UInt16
    ) -> RideHorizonStatusState {
        // Gate presentation-derived headroom severity, trend, and guidance strictly on Balance.
        // Explicit faults, configured user alarms, and common staleness remain active in all modes.
        let usesHeadroom = mode == .balance && !headroomStale
        return RideHorizonStatusState.resolve(
            isStale: commonStale,
            warningTitle: warningTitle,
            warningSeverity: warningSeverity,
            headroomPermille: usesHeadroom ? headroomPermille : nil,
            trend: usesHeadroom ? trend : .unavailable,
            alarmThresholdPermille: alarmThresholdPermille
        )
    }

    var statusState: RideHorizonStatusState {
        Self.resolveStatusState(
            mode: rideMode,
            commonStale: commonStale,
            headroomStale: headroomStale,
            warningTitle: warningTitle,
            warningSeverity: telemetry?.rideWarningSeverity,
            headroomPermille: activeHeadroomPermille,
            trend: projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    var headroomState: RideHorizonStatusState {
        RideHorizonStatusState.resolve(
            isStale: headroomStale,
            warningTitle: nil,
            headroomPermille: activeHeadroomPermille,
            trend: headroomStale ? .unavailable : projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    public var body: some View {
        let visualAlert = statusState.visualAlert
        GeometryReader { geometry in
            let bounds = geometry.frame(in: .global)
            let obstruction = musicCompactPlayerFrame?.intersection(bounds)
            let visibleHeight =
                obstruction.map {
                    $0.isNull || $0.isEmpty ? geometry.size.height : max(0, $0.minY - bounds.minY - 12)
                } ?? geometry.size.height
            let landscape =
                verticalSizeClass == .compact
                || geometry.size.width > geometry.size.height * 1.15

            ZStack(alignment: .top) {
                if landscape {
                    landscapeBody(visibleHeight: visibleHeight, width: geometry.size.width)
                } else {
                    portraitBody(
                        visibleHeight: visibleHeight,
                        width: geometry.size.width,
                        topSafeAreaInset: geometry.safeAreaInsets.top
                    )
                }

                RideHorizonWarningWashOverlay(alert: visualAlert)

                if !hostOwnsWarningEdge {
                    RideHorizonWarningEdgeOverlay(alert: visualAlert)
                }
            }
        }
        .background {
            RideHorizonTheme.canvas.ignoresSafeArea()
        }
        .foregroundStyle(RideHorizonTheme.ink)
        .preference(key: RideHorizonAlertPreferenceKey.self, value: visualAlert)
        .onAppear {
            restoredBannerLifecycle.update(from: nil, to: operatingProjection)
        }
        .onChange(of: operatingProjection) { previous, updated in
            restoredBannerLifecycle.update(from: previous, to: updated)
        }
        .onDisappear {
            restoredBannerLifecycle.stop()
        }
    }

    private var isChargePanelActive: Bool {
        rideMode != .unavailable && operatingProjection?.usesChargePanel == true && !commonStale
    }

    @ViewBuilder
    private func portraitBody(
        visibleHeight: CGFloat,
        width: CGFloat,
        topSafeAreaInset: CGFloat
    ) -> some View {
        let layout = HorizonPortraitLayout(visibleHeight: visibleHeight, dynamicTypeSize: dynamicTypeSize)
        let compact = layout.compact
        let metrics = layout.portraitMetrics(width: width, visibleHeight: visibleHeight)
        let speedPointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize
            ? 56
            : (139 * metrics.heroScale)

        let content = VStack(spacing: 0) {
            scenicHeaderSection(
                scenicHeight: metrics.scenicHeight,
                speedPointSize: speedPointSize,
                compact: compact,
                includesTopBar: true,
                topSafeAreaInset: topSafeAreaInset,
                portraitMetrics: layout.usesLargeTextReflow || metrics.scenicHeight < 320 ? nil : metrics
            )

            if layout.usesLargeTextReflow {
                lowerInstrumentPanel(compact: compact)
                    .padding(.horizontal, 24)
                    .padding(.top, compact ? 8 : 14)
                    .padding(.bottom, compact ? 8 : 10)
            } else {
                portraitLowerPanel(metrics: metrics, compact: compact)

                if hasFooter {
                    footer
                        .padding(.horizontal, metrics.x(24))
                }
            }
        }
        .frame(width: width, alignment: .top)

        if layout.usesLargeTextReflow {
            ScrollView(.vertical, showsIndicators: false) {
                content
            }
            .frame(width: width, height: visibleHeight, alignment: .top)
            .accessibilityIdentifier("ride.horizon.large-text-scroll")
        } else {
            content
                .frame(width: width, height: visibleHeight, alignment: .top)
        }
    }

    /// Intrinsic-height instrument hierarchy shared by large-text portrait and landscape.
    private func lowerInstrumentPanel(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 10 : 16) {
            primaryInstrumentPair(compact: compact)
            Rectangle()
                .fill(RideHorizonTheme.instrumentBase)
                .frame(height: 1)
                .accessibilityHidden(true)
            secondaryMetricsRow(compact: compact)
            if hasFooter {
                footer
            }
        }
    }

    private func landscapeBody(visibleHeight: CGFloat, width: CGFloat) -> some View {
        let scenicWidth = max(220, width * 0.48)
        let scenicHeight = max(180, visibleHeight - 8)
        let speedPointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize ? 52 : min(92, max(58, scenicHeight * 0.30))

        let metricsColumn = lowerInstrumentPanel(compact: true)
            .padding(.top, 8)
            .padding(.trailing, 16)
            .padding(.bottom, 12)

        return HStack(alignment: .top, spacing: 18) {
            scenicHeaderSection(
                scenicHeight: scenicHeight,
                speedPointSize: speedPointSize,
                compact: true,
                includesTopBar: true
            )
            .frame(width: scenicWidth, height: scenicHeight)
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))

            if usesLargeTextReflow || hasFooter {
                ScrollView(.vertical, showsIndicators: false) {
                    metricsColumn
                }
                .frame(maxWidth: .infinity, maxHeight: visibleHeight, alignment: .top)
            } else {
                metricsColumn
                    .frame(maxWidth: .infinity, maxHeight: visibleHeight, alignment: .top)
            }
        }
        .frame(width: width, height: visibleHeight, alignment: .top)
    }

    @ViewBuilder
    private func statusPillContent(
        scale: CGFloat,
        minWidth: CGFloat,
        minHeight: CGFloat,
        maxWidth: CGFloat
    ) -> some View {
        if !isOperatingMissing {
            if let pill = statusState.pillSpec {
                RideHorizonPillBadge(
                    text: pill.text,
                    fill: pill.fill,
                    foreground: pill.foreground,
                    scale: scale,
                    minWidth: minWidth,
                    minHeight: minHeight,
                    maxWidth: maxWidth,
                    accessibilityIdentifier: pill.identifier
                )
            } else if restoredBannerLifecycle.isVisible {
                RideHorizonPillBadge(
                    text: "Signal restored",
                    fill: RideHorizonTheme.badgeDarkFill,
                    foreground: RideHorizonTheme.instrumentIvory,
                    scale: scale,
                    minWidth: minWidth,
                    minHeight: minHeight,
                    maxWidth: maxWidth,
                    accessibilityIdentifier: "ride.horizon.restored"
                )
            } else if rideMode != .unavailable,
                let vehicleContext,
                !vehicleContext.isEmpty,
                !commonStale
            {
                RideHorizonPillBadge(
                    text: vehicleContext,
                    fill: RideHorizonTheme.badgeDarkFill,
                    foreground: RideHorizonTheme.instrumentIvory,
                    scale: scale,
                    minWidth: minWidth,
                    minHeight: minHeight,
                    maxWidth: maxWidth,
                    accessibilityIdentifier: "ride.horizon.context"
                )
            }

            if rideMode != .unavailable, let speedActionTitle, let onSpeedAction {
                Button(speedActionTitle, action: onSpeedAction)
                    .font(.system(size: max(12, 13 * scale), weight: .semibold))
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 6)
                    .background(RideHorizonTheme.elevatedSurface.opacity(0.92), in: Capsule())
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("vesc.drivetrain.open")
            }
        }
    }

    private func scenicHeaderSection(
        scenicHeight: CGFloat,
        speedPointSize: CGFloat,
        compact: Bool,
        includesTopBar: Bool,
        topSafeAreaInset: CGFloat = 0,
        portraitMetrics: HorizonPortraitLayout.PortraitMetrics? = nil
    ) -> some View {
        let bannerTop = (scenicHeight * (244.0 / 470.0)).rounded()
        let activeChargingHero = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
        let isMoving = operatingProjection?.isMoving ?? (!isCharging && (speedMmPerS ?? 0) > 0)
        let badgeScale = portraitMetrics?.heroScale ?? 1.0
        let badgeMinHeight: CGFloat = portraitMetrics.map { max(26, 34 * $0.scenicScaleY) } ?? (compact ? 30 : 34)
        let badgeMinWidth: CGFloat = portraitMetrics.map { 122 * $0.widthScale } ?? (compact ? 104 : 122)
        let badgeMaxWidth: CGFloat =
            portraitMetrics.map { min(358 * $0.widthScale, max(122, $0.width - 32)) } ?? 358

        let isRestoringColor = operatingProjection?.isRestoredTransition ?? false

        return ZStack(alignment: .top) {
            ZStack(alignment: .bottom) {
                RideHorizonBackdrop(
                    isStale: commonStale,
                    scene: scenePreferences,
                    isMoving: isMoving,
                    isCharging: activeChargingHero,
                    chargeProgressPercent: batteryPercent,
                    chargeSparkActive: operatingProjection?.chargeSparkActive ?? activeChargingHero,
                    isRestoringColor: isRestoringColor
                )
                .frame(height: scenicHeight + topSafeAreaInset)
                .clipped()

                HorizonFootpadRidgeOverlay(
                    vehicleKind: rideLayout.resolvedVehicleKind,
                    telemetry: telemetry,
                    now: now,
                    scene: scenePreferences,
                    isStale: commonStale,
                    operatingLabel: operatingProjection?.label,
                    padGlowEngaged: operatingProjection?.padGlowEngaged ?? false
                )
                .frame(height: scenicHeight)
            }
            .frame(height: scenicHeight + topSafeAreaInset, alignment: .top)
            .horizonSignalSaturation(
                isStale: commonStale,
                isRestoringColor: isRestoringColor,
                ownsLayer: true
            )
            .offset(y: -topSafeAreaInset)
            .frame(height: scenicHeight, alignment: .top)

            ZStack(alignment: .top) {
                if let portraitMetrics {
                    if includesTopBar {
                        topBar
                            .padding(.top, compact ? max(4, portraitMetrics.scenicY(15)) : portraitMetrics.scenicY(15))
                    }

                    if activeChargingHero {
                        chargingHeroReferenceReadout(metrics: portraitMetrics)
                    } else {
                        speedHeroReferenceReadout(metrics: portraitMetrics)
                    }

                    VStack(spacing: 8) {
                        statusPillContent(
                            scale: badgeScale,
                            minWidth: badgeMinWidth,
                            minHeight: badgeMinHeight,
                            maxWidth: badgeMaxWidth
                        )
                    }
                    .padding(.top, bannerTop)
                } else {
                    // Flow hero and pill vertically in compact, landscape, and large-text modes so
                    // alerts and context pills never overlap scaled speed digits.
                    VStack(spacing: compact ? 6 : 8) {
                        if includesTopBar {
                            topBar
                                .padding(.top, compact ? 2 : 6)
                        }

                        Spacer(minLength: 0)

                        if activeChargingHero {
                            chargingHeroReadout(compact: compact)
                        } else {
                            speedHeroReadout(pointSize: speedPointSize, compact: compact)
                        }

                        statusPillContent(
                            scale: compact ? 0.9 : 1.0,
                            minWidth: badgeMinWidth,
                            minHeight: badgeMinHeight,
                            maxWidth: badgeMaxWidth
                        )
                        .padding(.horizontal, 16)

                        Spacer(minLength: 0)
                    }
                    .frame(maxWidth: .infinity)
                    .frame(height: scenicHeight, alignment: .top)
                }
            }
            .frame(height: scenicHeight, alignment: .top)
            .clipped()
        }
        .frame(height: scenicHeight, alignment: .top)
    }

    static func speedHeroAccessibilityValue(
        baseValue: String,
        statusLabel: String?
    ) -> String {
        let trimmedStatus = statusLabel?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !trimmedStatus.isEmpty,
            !baseValue.localizedCaseInsensitiveContains(trimmedStatus)
        else {
            return baseValue
        }
        return rideAccessibilityValue([baseValue, trimmedStatus])
    }

    private func speedHeroReferenceReadout(metrics: HorizonPortraitLayout.PortraitMetrics) -> some View {
        let heroInk = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale).ink
        let statusLabel = operatingProjection.flatMap { $0.displayText.isEmpty ? nil : $0.displayText }
        let subtitleText: String =
            if isOperatingMissing {
                statusLabel ?? ""
            } else if let statusLabel {
                "\(heroSpeed.unitText)  ·  \(statusLabel)"
            } else {
                heroSpeed.unitText
            }
        let speedValue =
            (isOperatingMissing || heroSpeed.isUnavailableOrStale || heroSpeed.valueText == "--")
            ? "—"
            : heroSpeed.valueText
        let speedSize = 139 * metrics.heroScale
        let subtitleSize = (statusLabel == nil ? 23 : 21) * metrics.heroScale

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(190),
                baselineY: metrics.scenicY(191),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 24)
            ) {
                Text(speedValue)
                    .font(.system(size: speedSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-9 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .allowsTightening(true)
                    .contentTransition(.identity)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(223),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 32)
            ) {
                Text(subtitleText)
                    .font(.system(size: subtitleSize, weight: .semibold))
                    .tracking(-0.3 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.width, height: metrics.scenicHeight, alignment: .topLeading)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(heroSpeed.captionText)
        .accessibilityValue(
            Self.speedHeroAccessibilityValue(
                baseValue: heroSpeed.accessibilityValue,
                statusLabel: statusLabel
            )
        )
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func chargingHeroReferenceReadout(metrics: HorizonPortraitLayout.PortraitMetrics) -> some View {
        let palette = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale)
        let heroInk = palette.ink
        let arcColor =
            palette.isDay
            ? Color(red: 0x07 / 255.0, green: 0x59 / 255.0, blue: 0x58 / 255.0)
            : Color(red: 0x86 / 255.0, green: 0xFF / 255.0, blue: 0xE1 / 255.0)
        let percent = batteryPercent.map { max(0, min(100, $0)) }
        let percentAccessibility = percent.map { "\($0)%" } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let title = operatingProjection?.displayText ?? (percent == 100 ? "Battery full" : "Charging")
        let baseValueSize: CGFloat = percent == 100 ? 90 : 102
        let valueSize = baseValueSize * metrics.heroScale
        let unitSize = (baseValueSize * 0.48).rounded() * metrics.heroScale
        let arcScale = min(metrics.widthScale, metrics.scenicScaleY)
        let arcTop = metrics.scenicY(188) - 123.0 * arcScale

        let readoutText: Text =
            if let percent {
                formattedUnitValueText(
                    value: "\(percent)",
                    unit: "%",
                    valueSize: valueSize,
                    unitSize: unitSize,
                    unitTracking: -0.2 * metrics.heroScale
                )
            } else {
                Text(RideCockpitTelemetryFormatter.unavailablePlaceholder)
                    .font(.system(size: valueSize, weight: .semibold))
                    .tracking(-valueSize * 0.045)
            }

        return ZStack(alignment: .topLeading) {
            HorizonChargingArcView(
                percent: percent ?? 0,
                trackColor: heroInk.opacity(0.19),
                progressColor: arcColor
            )
            .frame(width: metrics.width, height: 185 * metrics.scenicScaleY)
            .offset(y: arcTop)
            .accessibilityHidden(true)

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(181),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 64)
            ) {
                readoutText
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(222),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 64)
            ) {
                Text(title)
                    .font(.system(size: 23 * metrics.heroScale, weight: .semibold))
                    .tracking(-0.3 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.width, height: metrics.scenicHeight, alignment: .topLeading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(percentAccessibility)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private var headroomPercentText: String {
        activeHeadroomPermille.map { RideUnits.permillePercentText($0) + "%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
    }

    private var batteryReadout: (active: Int?, percentText: String, label: String, accessibilityValue: String) {
        let active = activeBatteryPercent
        let percentText =
            active.map { "\(RideUnits.percentText($0))%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let label =
            (isBatteryEstimated && active != nil)
            ? "\(pevLocalizedText("ride.cockpit.estimated")) \(pevLocalizedText("ride.cockpit.battery.label").lowercased())"
            : pevLocalizedText("ride.cockpit.battery.label")
        return (active, percentText, label, buildBatteryAccessibilityValue(activeBattery: active))
    }

    private var chargingReadout:
        (
            activePackVoltageText: String?,
            voltageNumber: String,
            activeChargePowerWattsText: String?,
            chargePowerParts: (value: String, unit: String?),
            ended: Bool
        )
    {
        let activePackVoltageText = commonStale ? nil : packVoltageText
        let activeChargePowerWattsText = commonStale ? nil : chargePowerWattsText
        let voltageNumber = activePackVoltageText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let chargePowerParts: (value: String, unit: String?) = {
            let text = activeChargePowerWattsText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
            let pieces = text.split(separator: " ", maxSplits: 1).map { String($0) }
            return (pieces.first ?? text, pieces.count > 1 ? pieces[1] : nil)
        }()
        return (
            activePackVoltageText,
            voltageNumber,
            activeChargePowerWattsText,
            chargePowerParts,
            operatingProjection?.label == .chargingStopped
        )
    }

    @ViewBuilder
    private func readingsControl<Content: View>(
        label: String,
        value: String,
        identifier: String,
        @ViewBuilder content: () -> Content
    ) -> some View {
        if let onOpenReadings {
            Button(action: onOpenReadings) {
                content()
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(label)
            .accessibilityValue(value)
            .accessibilityHint(pevLocalizedText("ride.readings.open"))
            .accessibilityIdentifier(identifier)
        } else {
            content()
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label)
                .accessibilityValue(value)
                .accessibilityIdentifier(identifier)
        }
    }

    @ViewBuilder
    private func summaryRowControl<Content: View>(_ row: Content) -> some View {
        if let onOpenReadings {
            row
                .contentShape(Rectangle())
                .onTapGesture(perform: onOpenReadings)
                .accessibilityAction(named: pevLocalizedText("ride.readings.open"), onOpenReadings)
        } else {
            row
        }
    }

    private func formattedUnitValueText(
        value: String,
        unit: String?,
        valueSize: CGFloat,
        unitSize: CGFloat,
        unitTracking: CGFloat = -0.2
    ) -> Text {
        let numberText = Text(value)
            .font(.system(size: valueSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-valueSize * 0.045)
        guard let unit, !unit.isEmpty else { return numberText }
        let unitText = Text(" \(unit)")
            .font(.system(size: unitSize, weight: .medium))
            .tracking(unitTracking)
        return Text("\(numberText)\(unitText)")
    }

    private func portraitUnitValueText(value: String, unit: String?, scale s: CGFloat) -> Text {
        formattedUnitValueText(
            value: value,
            unit: unit,
            valueSize: 47 * s,
            unitSize: (47 * 0.48).rounded() * s,
            unitTracking: -0.2 * s
        )
    }

    private func portraitLowerPanel(metrics: HorizonPortraitLayout.PortraitMetrics, compact: Bool) -> some View {
        let panelHeight =
            hasFooter
            ? min(metrics.lowerHeight, 236 * metrics.lowerScaleY)
            : max(0, metrics.lowerHeight)

        return ZStack(alignment: .topLeading) {
            portraitPrimaryInstruments(metrics: metrics, compact: compact)

            Rectangle()
                .fill(RideHorizonTheme.instrumentBase)
                .frame(width: metrics.x(342), height: 1)
                .offset(x: metrics.x(24), y: metrics.lowerY(609))
                .accessibilityHidden(true)

            portraitSummaryRow(metrics: metrics, panelHeight: panelHeight)
        }
        .frame(width: metrics.width, height: panelHeight, alignment: .topLeading)
    }

    private func portraitPrimaryInstruments(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        compact: Bool
    ) -> some View {
        let leftColumnWidth = metrics.x(190)
        let rightColumnX = metrics.x(200)
        let rightColumnWidth = metrics.x(190)
        let columnHeight = max(0, metrics.lowerY(600))

        return ZStack(alignment: .topLeading) {
            Group {
                if rideMode == .unavailable {
                    portraitUnavailableLeadingColumn(metrics: metrics, height: columnHeight)
                } else if isChargePanelActive {
                    portraitChargeLeadingColumn(metrics: metrics, height: columnHeight)
                } else if isOperatingMissing {
                    portraitMissingLeadingColumn(metrics: metrics, height: columnHeight)
                } else {
                    switch rideMode {
                    case .balance:
                        portraitHeadroomLeadingColumn(metrics: metrics, height: columnHeight)
                    case .drive:
                        portraitPowerFlowLeadingColumn(metrics: metrics, compact: compact)
                    case .unavailable:
                        EmptyView()
                    }
                }
            }
            .frame(width: leftColumnWidth, height: columnHeight, alignment: .topLeading)

            Group {
                if isChargePanelActive && operatingProjection?.label != .chargingStopped {
                    portraitChargeTrailingColumn(metrics: metrics, height: columnHeight)
                } else {
                    portraitBatteryTrailingColumn(
                        metrics: metrics,
                        height: columnHeight,
                        isMissing: isOperatingMissing
                    )
                }
            }
            .frame(width: rightColumnWidth, height: columnHeight, alignment: .topLeading)
            .offset(x: rightColumnX)
        }
        .frame(width: metrics.width, height: columnHeight, alignment: .topLeading)
    }

    private func portraitHeadroomLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let valueSize = 51 * s
        return readingsControl(
            label: headroomLabel,
            value: headroomAccessibilityValue,
            identifier: headroomAccessibilityIdentifier
        ) {
            ZStack(alignment: .topLeading) {
                HorizonBaselineLayout(
                    anchorX: metrics.x(24),
                    baselineY: metrics.lowerY(493),
                    horizontal: .leading,
                    maxWidth: metrics.x(150)
                ) {
                    Text(headroomLabel)
                        .font(.system(size: 16 * s, weight: .medium))
                        .tracking(-0.3 * s)
                        .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                }

                HorizonBaselineLayout(
                    anchorX: metrics.x(23),
                    baselineY: metrics.lowerY(550),
                    horizontal: .leading,
                    maxWidth: metrics.x(152)
                ) {
                    Text(headroomPercentText)
                        .font(.system(size: valueSize, weight: .semibold))
                        .monospacedDigit()
                        .tracking(-valueSize * 0.045)
                        .foregroundStyle(headroomState.headroomColor)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .contentTransition(.identity)
                }

                RideHorizonHeadroomTrack(
                    headroomPermille: activeHeadroomPermille,
                    alarmThresholdPermille: projection.alarmThresholdPermille,
                    fillColor: headroomState.headroomColor
                )
                .frame(width: metrics.x(150), height: 18)
                .offset(x: metrics.x(24), y: metrics.lowerY(577) - 9)
            }
            .frame(width: metrics.x(190), height: height, alignment: .topLeading)
            .contentShape(Rectangle())
            .transaction { $0.animation = nil }
        }
    }

    private func portraitPowerFlowLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        compact: Bool
    ) -> some View {
        let activeCharging = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
        let labelRowHeight = instrumentLabelRowHeight(compact: compact)
        let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
        let powerColumn = HorizonPowerFlowInstrument(
            projection: mobileProjectHorizonPowerFlow(
                input: powerFlowInput(activeCharging: activeCharging)
            ),
            isStale: commonStale,
            compact: compact,
            labelRowHeight: labelRowHeight,
            valueRowHeight: valueRowHeight,
            portraitMetrics: metrics
        )
        .frame(width: metrics.x(166), alignment: .leading)
        .padding(.leading, metrics.x(24))
        .frame(height: max(0, metrics.lowerY(600)), alignment: .topLeading)
        .contentShape(Rectangle())

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    powerColumn
                }
                .buttonStyle(.plain)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
            } else {
                powerColumn
            }
        }
    }

    private func portraitMissingLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let valueSize = 45 * s
        let labelText = rideMode == .balance ? headroomLabel : "Power"
        let identifier = rideMode == .balance ? headroomAccessibilityIdentifier : "ride.horizon.power"
        let accessibilityValue =
            rideMode == .balance ? headroomAccessibilityValue : pevLocalizedText("metric.availability.unavailable")

        return readingsControl(
            label: labelText,
            value: accessibilityValue,
            identifier: identifier
        ) {
            ZStack(alignment: .topLeading) {
                HorizonBaselineLayout(
                    anchorX: metrics.x(24),
                    baselineY: metrics.lowerY(493),
                    horizontal: .leading,
                    maxWidth: metrics.x(150)
                ) {
                    Text(labelText)
                        .font(.system(size: 16 * s, weight: .medium))
                        .tracking(-0.3 * s)
                        .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                }

                HorizonBaselineLayout(
                    anchorX: metrics.x(23),
                    baselineY: metrics.lowerY(550),
                    horizontal: .leading,
                    maxWidth: metrics.x(152)
                ) {
                    Text(RideCockpitTelemetryFormatter.unavailablePlaceholder)
                        .font(.system(size: valueSize, weight: .semibold))
                        .monospacedDigit()
                        .tracking(-valueSize * 0.045)
                        .foregroundStyle(RideHorizonTheme.instrumentIvory)
                        .lineLimit(1)
                }

                RideHorizonBatteryTrack(batteryPercent: nil)
                    .frame(width: metrics.x(150), height: 18)
                    .offset(x: metrics.x(24), y: metrics.lowerY(577) - 9)
            }
            .frame(width: metrics.x(190), height: height, alignment: .topLeading)
            .contentShape(Rectangle())
        }
    }

    private func portraitUnavailableLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text(pevLocalizedText("ride.horizon.controls"))
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(542),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text(pevLocalizedText("ride.horizon.unavailable"))
                    .font(.system(size: 24 * s, weight: .semibold))
                    .tracking(-0.3 * s)
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(568),
                horizontal: .leading,
                maxWidth: metrics.x(172)
            ) {
                Text(pevLocalizedText("ride.horizon.vehicle_type_not_confirmed"))
                    .font(.system(size: 14 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(2)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride.horizon.pending_vehicle")
    }

    private func portraitChargeLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let charge = chargingReadout
        let valueText = portraitUnitValueText(
            value: charge.voltageNumber,
            unit: charge.activePackVoltageText == nil ? nil : RideUnits.voltageUnit,
            scale: s
        )

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text("Pack voltage")
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(23),
                baselineY: metrics.lowerY(550),
                horizontal: .leading,
                maxWidth: metrics.x(168)
            ) {
                valueText
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
    }

    private func portraitChargeTrailingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let charge = chargingReadout
        let valueText = portraitUnitValueText(
            value: charge.chargePowerParts.value,
            unit: charge.chargePowerParts.unit,
            scale: s
        )

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(493),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                Text("Charge power")
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(550),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                valueText
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
            }

            if charge.activeChargePowerWattsText == nil {
                HorizonBaselineLayout(
                    anchorX: metrics.x(166),
                    baselineY: metrics.lowerY(583),
                    horizontal: .trailing,
                    maxWidth: metrics.x(150)
                ) {
                    Text("Unavailable")
                        .font(.system(size: 14 * s, weight: .medium))
                        .tracking(-0.3 * s)
                        .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        .lineLimit(1)
                }
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
    }

    private func portraitBatteryTrailingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat,
        isMissing: Bool
    ) -> some View {
        let s = metrics.lowerFontScale
        let battery = batteryReadout
        let valueSize = (isMissing ? 45 : 51) * s

        return readingsControl(
            label: pevLocalizedText("ride.cockpit.battery.label"),
            value: battery.accessibilityValue,
            identifier: batteryAccessibilityIdentifier
        ) {
            ZStack(alignment: .topLeading) {
                HorizonBaselineLayout(
                    anchorX: metrics.x(166),
                    baselineY: metrics.lowerY(493),
                    horizontal: .trailing,
                    maxWidth: metrics.x(150)
                ) {
                    Text(battery.label)
                        .font(.system(size: 16 * s, weight: .medium))
                        .tracking(-0.3 * s)
                        .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                }

                HorizonBaselineLayout(
                    anchorX: metrics.x(166),
                    baselineY: metrics.lowerY(550),
                    horizontal: .trailing,
                    maxWidth: metrics.x(150)
                ) {
                    Text(battery.percentText)
                        .font(.system(size: valueSize, weight: .semibold))
                        .monospacedDigit()
                        .tracking(-valueSize * 0.045)
                        .foregroundStyle(RideHorizonTheme.instrumentIvory)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .contentTransition(.identity)
                }

                RideHorizonBatteryTrack(batteryPercent: battery.active)
                    .frame(width: metrics.x(150), height: 18)
                    .offset(x: metrics.x(16), y: metrics.lowerY(577) - 9)
            }
            .frame(width: metrics.x(190), height: height, alignment: .topLeading)
            .contentShape(Rectangle())
            .transaction { $0.animation = nil }
        }
    }

    private func portraitSummaryRow(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        panelHeight: CGFloat
    ) -> some View {
        let summary = secondarySummary
        let balance = summary.balance
        let resolvedMetrics = summary.metrics
        let s = metrics.lowerFontScale
        let valueSize = 29 * s
        let driveUnitSize = (29 * 0.48).rounded() * s
        let rowTop = metrics.lowerY(610)
        let rowHeight = max(0, panelHeight - rowTop)

        let row = ZStack(alignment: .topLeading) {
            if balance {
                let slots: [(originX: CGFloat, width: CGFloat, anchorX: CGFloat, maxWidth: CGFloat)] = [
                    (0, 98, HorizonPortraitLayout.balanceSummaryX[0], 84),
                    (98, 93, HorizonPortraitLayout.balanceSummaryX[1] - 98, 86),
                    (191, 95, HorizonPortraitLayout.balanceSummaryX[2] - 191, 88),
                    (286, 104, HorizonPortraitLayout.balanceSummaryX[3] - 286, 84),
                ]
                ForEach(Array(resolvedMetrics.prefix(slots.count).enumerated()), id: \.offset) { index, metric in
                    let slot = slots[index]
                    let centerX = metrics.x(slot.anchorX)
                    let maxWidth = metrics.x(slot.maxWidth)
                    ZStack(alignment: .topLeading) {
                        HorizonBaselineLayout(
                            anchorX: centerX,
                            baselineY: metrics.lowerY(638) - rowTop,
                            horizontal: .center,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.label)
                                .font(.system(size: 15 * s, weight: .medium))
                                .tracking(-0.3 * s)
                                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                                .lineLimit(1)
                                .minimumScaleFactor(0.75)
                        }

                        HorizonBaselineLayout(
                            anchorX: centerX,
                            baselineY: metrics.lowerY(674) - rowTop,
                            horizontal: .center,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.value)
                                .font(.system(size: valueSize, weight: .semibold))
                                .monospacedDigit()
                                .tracking(-valueSize * 0.045)
                                .foregroundStyle(RideHorizonTheme.instrumentIvory)
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }

                        if !metric.unit.isEmpty {
                            HorizonBaselineLayout(
                                anchorX: centerX,
                                baselineY: metrics.lowerY(697) - rowTop,
                                horizontal: .center,
                                maxWidth: maxWidth
                            ) {
                                Text(metric.unit)
                                    .font(.system(size: 15 * s, weight: .medium))
                                    .tracking(-0.3 * s)
                                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.8)
                            }
                        }
                    }
                    .frame(width: metrics.x(slot.width), height: rowHeight, alignment: .topLeading)
                    .offset(x: metrics.x(slot.originX))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(metric.label)
                    .accessibilityValue(metric.accessibilityValue)
                    .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            } else {
                // Anchors 24 / 141 / 366 with non-overlapping maxWidths across long values.
                let slots:
                    [(
                        originX: CGFloat,
                        width: CGFloat,
                        anchorX: CGFloat,
                        horizontal: HorizonPortraitLayout.ColumnAlignment,
                        maxWidth: CGFloat
                    )] = [
                        (0, 136, HorizonPortraitLayout.driveSummaryX[0], .leading, 110),
                        (136, 138, HorizonPortraitLayout.driveSummaryX[1] - 136, .leading, 132),
                        (274, 116, HorizonPortraitLayout.driveSummaryX[2] - 274, .trailing, 100),
                    ]
                ForEach(Array(resolvedMetrics.prefix(slots.count).enumerated()), id: \.offset) { index, metric in
                    let slot = slots[index]
                    let anchorX = metrics.x(slot.anchorX)
                    let maxWidth = metrics.x(slot.maxWidth)
                    let inlineValue = formattedUnitValueText(
                        value: metric.value,
                        unit: metric.unit,
                        valueSize: valueSize,
                        unitSize: driveUnitSize,
                        unitTracking: -0.2 * s
                    )
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)

                    ZStack(alignment: .topLeading) {
                        HorizonBaselineLayout(
                            anchorX: anchorX,
                            baselineY: metrics.lowerY(647) - rowTop,
                            horizontal: slot.horizontal,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.label)
                                .font(.system(size: 15 * s, weight: .medium))
                                .tracking(-0.3 * s)
                                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                                .lineLimit(1)
                                .minimumScaleFactor(0.75)
                        }

                        HorizonBaselineLayout(
                            anchorX: anchorX,
                            baselineY: metrics.lowerY(687) - rowTop,
                            horizontal: slot.horizontal,
                            maxWidth: maxWidth
                        ) {
                            inlineValue
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }
                    }
                    .frame(width: metrics.x(slot.width), height: rowHeight, alignment: .topLeading)
                    .offset(x: metrics.x(slot.originX))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(metric.label)
                    .accessibilityValue(metric.accessibilityValue)
                    .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            }
        }
        .frame(width: metrics.width, height: rowHeight, alignment: .topLeading)
        .offset(y: rowTop)

        return summaryRowControl(row)
    }

    private func chargingHeroReadout(compact: Bool) -> some View {
        let palette = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale)
        let heroInk = palette.ink
        let arcColor =
            palette.isDay
            ? Color(red: 0x07 / 255.0, green: 0x59 / 255.0, blue: 0x58 / 255.0)
            : Color(red: 0x86 / 255.0, green: 0xFF / 255.0, blue: 0xE1 / 255.0)
        let percent = batteryPercent.map { max(0, min(100, $0)) }
        let percentText = percent.map { "\($0)%" } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let title = operatingProjection?.displayText ?? (percent == 100 ? "Battery full" : "Charging")
        let pointSize: CGFloat = dynamicTypeSize.isAccessibilitySize ? 52 : (compact ? 74 : (percent == 100 ? 86 : 98))
        let heroHeight: CGFloat = compact ? 150 : 185

        return ZStack(alignment: .top) {
            HorizonChargingArcView(
                percent: percent ?? 0,
                trackColor: heroInk.opacity(0.19),
                progressColor: arcColor
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityHidden(true)

            VStack(spacing: 0) {
                Text(percentText)
                    .font(.system(size: pointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-pointSize * 0.05)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)

                Text(title)
                    .font(.system(size: compact ? 17 : 22, weight: .semibold))
                    .tracking(-0.3)
                    .foregroundStyle(heroInk)
                    .shadow(
                        color: Color(red: 0x16 / 255.0, green: 0x10 / 255.0, blue: 0x23 / 255.0).opacity(0.6),
                        radius: 3,
                        y: 1
                    )
                    .lineLimit(1)
            }
            .padding(.top, compact ? 30 : 38)
        }
        .frame(maxWidth: .infinity, maxHeight: heroHeight)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(percentText)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func speedHeroReadout(pointSize: CGFloat, compact: Bool) -> some View {
        let heroInk = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale).ink
        let statusLabel = operatingProjection.flatMap { $0.displayText.isEmpty ? nil : $0.displayText }
        let missingText = isOperatingMissing ? statusLabel : nil
        let subtitleText: String =
            if let missingText {
                missingText
            } else if let statusLabel {
                "\(heroSpeed.unitText)  ·  \(statusLabel)"
            } else {
                heroSpeed.unitText
            }
        return VStack(spacing: 0) {
            Text(
                (isOperatingMissing || heroSpeed.isUnavailableOrStale || heroSpeed.valueText == "--")
                    ? "—"
                    : heroSpeed.valueText
            )
            .font(.system(size: pointSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-pointSize * 0.05)
            .foregroundStyle(heroInk)
            .lineLimit(1)
            .minimumScaleFactor(0.65)
            .allowsTightening(true)
            .contentTransition(.identity)
            .padding(.horizontal, 12)
            .padding(.vertical, compact ? -10 : -16)

            Text(subtitleText)
                .font(.system(size: compact ? 18 : 21, weight: .semibold))
                .tracking(-0.3)
                .foregroundStyle(heroInk)
                .shadow(
                    color: Color(red: 0x16 / 255.0, green: 0x10 / 255.0, blue: 0x23 / 255.0).opacity(0.6), radius: 3,
                    y: 1
                )
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(heroSpeed.captionText)
        .accessibilityValue(
            Self.speedHeroAccessibilityValue(
                baseValue: heroSpeed.accessibilityValue,
                statusLabel: statusLabel
            )
        )
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func batteryColumnView(compact: Bool) -> some View {
        let battery = batteryReadout
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize : (compact ? 40 : 51)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let effectiveLabelRowHeight = HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: labelPointSize,
            compact: compact
        )
        let effectiveValueRowHeight = HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: valuePointSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: false,
            compact: compact
        )
        let readingAlignment = HorizonPortraitLayout.primaryTrailingColumnAlignment(for: dynamicTypeSize)

        return readingsControl(
            label: pevLocalizedText("ride.cockpit.battery.label"),
            value: battery.accessibilityValue,
            identifier: batteryAccessibilityIdentifier
        ) {
            VStack(alignment: readingAlignment.horizontal, spacing: compact ? 3 : 4) {
                Text(battery.label)
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: effectiveLabelRowHeight, alignment: readingAlignment.frame)

                Text(battery.percentText)
                    .font(.system(size: valuePointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valuePointSize * 0.045)
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.6)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .contentTransition(.identity)
                    .frame(height: effectiveValueRowHeight, alignment: readingAlignment.bottomFrame)

                RideHorizonBatteryTrack(batteryPercent: battery.active)
                    .padding(.top, 2)
            }
            .frame(maxWidth: .infinity, alignment: readingAlignment.frame)
            .contentShape(Rectangle())
            .transaction { $0.animation = nil }
        }
    }

    private func headroomBatteryPair(compact: Bool) -> some View {
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize : (compact ? 40 : 51)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let labelRowHeight = HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: labelPointSize,
            compact: compact
        )
        let valueRowHeight = HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: valuePointSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: false,
            compact: compact
        )

        let headroomReading = readingsControl(
            label: headroomLabel,
            value: headroomAccessibilityValue,
            identifier: headroomAccessibilityIdentifier
        ) {
            VStack(alignment: .leading, spacing: compact ? 3 : 4) {
                Text(headroomLabel)
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: labelRowHeight, alignment: .leading)

                Text(headroomPercentText)
                    .font(.system(size: valuePointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valuePointSize * 0.045)
                    .foregroundStyle(headroomState.headroomColor)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.6)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .contentTransition(.identity)
                    .frame(height: valueRowHeight, alignment: .bottomLeading)

                RideHorizonHeadroomTrack(
                    headroomPermille: activeHeadroomPermille,
                    alarmThresholdPermille: projection.alarmThresholdPermille,
                    fillColor: headroomState.headroomColor
                )
                .padding(.top, 2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .transaction { $0.animation = nil }
        }

        return pairedInstrumentColumns(
            compact: compact,
            normalSpacing: compact ? 20 : 28,
            leading: headroomReading,
            trailing: batteryColumnView(compact: compact)
        )
    }

    @ViewBuilder
    private func primaryInstrumentPair(compact: Bool) -> some View {
        if rideMode == .unavailable {
            pairedInstrumentColumns(
                compact: compact,
                normalSpacing: compact ? 18 : 24,
                leading: unavailableVehicleInstrument(compact: compact),
                trailing: batteryColumnView(compact: compact)
            )
        } else if operatingProjection?.usesChargePanel == true && !commonStale {
            chargingInstrumentPair(compact: compact)
        } else {
            switch rideMode {
            case .drive:
                let labelRowHeight = instrumentLabelRowHeight(compact: compact)
                let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
                let activeCharging = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
                let powerColumn = HorizonPowerFlowInstrument(
                    projection: mobileProjectHorizonPowerFlow(
                        input: powerFlowInput(activeCharging: activeCharging)
                    ),
                    isStale: commonStale,
                    compact: compact,
                    labelRowHeight: labelRowHeight,
                    valueRowHeight: valueRowHeight
                )
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())

                let powerReading = Group {
                    if let onOpenReadings {
                        Button(action: onOpenReadings) {
                            powerColumn
                        }
                        .buttonStyle(.plain)
                        .accessibilityHint(pevLocalizedText("ride.readings.open"))
                    } else {
                        powerColumn
                    }
                }
                pairedInstrumentColumns(
                    compact: compact,
                    normalSpacing: compact ? 18 : 24,
                    leading: powerReading,
                    trailing: batteryColumnView(compact: compact)
                )
            case .unavailable:
                EmptyView()
            case .balance:
                headroomBatteryPair(compact: compact)
            }
        }
    }

    private func instrumentLabelRowHeight(compact: Bool) -> CGFloat {
        HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: horizonInstrumentLabelSize,
            compact: compact
        )
    }

    private func instrumentValueRowHeight(compact: Bool, includesUnit: Bool = false) -> CGFloat {
        HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: horizonInstrumentValueSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: includesUnit,
            compact: compact
        )
    }

    @ViewBuilder
    private func pairedInstrumentColumns<Leading: View, Trailing: View>(
        compact: Bool,
        normalSpacing: CGFloat,
        leading: Leading,
        trailing: Trailing
    ) -> some View {
        if usesLargeTextReflow {
            VStack(alignment: .leading, spacing: compact ? 14 : 18) {
                leading.frame(maxWidth: .infinity, alignment: .leading)
                trailing.frame(maxWidth: .infinity, alignment: .leading)
            }
        } else {
            HStack(alignment: .top, spacing: normalSpacing) {
                leading
                trailing
            }
        }
    }

    private func unavailableVehicleInstrument(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            Text(pevLocalizedText("ride.horizon.controls"))
                .font(.system(size: compact ? 14 : 16, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                .lineLimit(1)
                .frame(height: compact ? 18 : 22, alignment: .leading)

            Text(pevLocalizedText("ride.horizon.unavailable"))
                .font(.system(size: compact ? 20 : 24, weight: .semibold))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentIvory)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .padding(.top, compact ? 8 : 12)

            Text(pevLocalizedText("ride.horizon.vehicle_type_not_confirmed"))
                .font(.system(size: compact ? 12 : 14, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                .lineLimit(2)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride.horizon.pending_vehicle")
    }

    private func chargingInstrumentPair(compact: Bool) -> some View {
        let labelRowHeight = instrumentLabelRowHeight(compact: compact)
        let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize * (47.0 / 51.0) : (compact ? 38 : 47)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let unitPointSize = usesLargeTextReflow ? horizonInstrumentUnitSize : (compact ? 15 : 18)
        let readingAlignment = HorizonPortraitLayout.primaryTrailingColumnAlignment(for: dynamicTypeSize)
        let charge = chargingReadout
        let activePackVoltageText = charge.activePackVoltageText
        let activeChargePowerWattsText = charge.activeChargePowerWattsText
        let voltageNumber = charge.voltageNumber
        let ended = charge.ended
        let battery = batteryReadout
        let activeBattery = battery.active
        let batteryPercentText = battery.percentText
        let chargePowerParts = charge.chargePowerParts

        let packVoltageColumn = VStack(alignment: .leading, spacing: compact ? 3 : 4) {
            Text("Pack voltage")
                .font(.system(size: labelPointSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: labelRowHeight, alignment: .leading)

            Group {
                if usesLargeTextReflow {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(voltageNumber)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(RideHorizonTheme.instrumentIvory)
                        if activePackVoltageText != nil {
                            Text(RideUnits.voltageUnit)
                                .font(.system(size: unitPointSize, weight: .medium))
                                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    HStack(alignment: .firstTextBaseline, spacing: 3) {
                        Text(voltageNumber)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(RideHorizonTheme.instrumentIvory)
                        if activePackVoltageText != nil {
                            Text(RideUnits.voltageUnit)
                                .font(.system(size: unitPointSize, weight: .medium))
                                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        }
                    }
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
                }
            }
            .frame(height: valueRowHeight, alignment: .bottomLeading)

            Spacer(minLength: 0).frame(height: 10)
        }
        .frame(maxWidth: .infinity, alignment: .leading)

        let chargeStatusColumn = VStack(alignment: readingAlignment.horizontal, spacing: compact ? 3 : 4) {
            if ended {
                Text(pevLocalizedText("ride.cockpit.battery.label"))
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: labelRowHeight, alignment: readingAlignment.frame)

                Text(batteryPercentText)
                    .font(.system(size: valuePointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valuePointSize * 0.045)
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: valueRowHeight, alignment: readingAlignment.bottomFrame)

                RideHorizonBatteryTrack(batteryPercent: activeBattery)
                    .padding(.top, 2)
            } else {
                Text("Charge power")
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: labelRowHeight, alignment: readingAlignment.frame)

                Group {
                    if usesLargeTextReflow {
                        VStack(alignment: readingAlignment.horizontal, spacing: 1) {
                            Text(chargePowerParts.value)
                                .font(.system(size: valuePointSize, weight: .semibold))
                                .monospacedDigit()
                                .tracking(-valuePointSize * 0.045)
                                .foregroundStyle(RideHorizonTheme.instrumentIvory)
                            if let unit = chargePowerParts.unit {
                                Text(unit)
                                    .font(.system(size: unitPointSize, weight: .medium))
                                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    } else {
                        Text(activeChargePowerWattsText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(RideHorizonTheme.instrumentIvory)
                            .lineLimit(1)
                            .minimumScaleFactor(0.65)
                    }
                }
                .frame(height: valueRowHeight, alignment: readingAlignment.bottomFrame)

                Text(activeChargePowerWattsText == nil ? "Unavailable" : "")
                    .font(
                        .system(
                            size: usesLargeTextReflow ? horizonInstrumentCaptionSize : (compact ? 12 : 14),
                            weight: .medium
                        )
                    )
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
            }
        }
        .frame(maxWidth: .infinity, alignment: readingAlignment.frame)

        return pairedInstrumentColumns(
            compact: compact,
            normalSpacing: compact ? 18 : 24,
            leading: packVoltageColumn,
            trailing: chargeStatusColumn
        )
    }

    private func buildBatteryAccessibilityValue(activeBattery: Int?) -> String {
        var parts: [String] = []
        if let activeBattery {
            parts.append("\(activeBattery)%")
            if isBatteryEstimated {
                parts.append(pevLocalizedText("ride.cockpit.estimated"))
            }
        }
        if let packVoltageText, !commonStale {
            parts.append("\(packVoltageText) \(RideUnits.voltageUnit)")
        }
        if let cellSpreadMillivolts, !commonStale {
            parts.append("\(cellSpreadMillivolts) mV")
        }
        guard !parts.isEmpty else {
            return pevLocalizedText("metric.availability.unavailable")
        }
        return rideAccessibilityValue(parts)
    }

    private var rangeSlotDecision: MobileHorizonRangeSlotDecisionDto {
        mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: showEstimatedRange,
                warning: hasThermalWarning ? .temperaturePushback : nil,
                learning: MobileHorizonRangeLearningInputDto(
                    isLive: !commonStale,
                    isStale: commonStale,
                    operatingState: nil,
                    chargeMode: nil,
                    packCapacityWh: rangeLearningEligible ? 1 : nil,
                    batteryReported: rangeLearningEligible
                        ? MobileHorizonBatteryReadingDto(
                            percent: UInt8(clamping: max(0, min(100, batteryPercent ?? 0))),
                            observedAtMs: 0
                        )
                        : nil,
                    batteryEstimated: nil,
                    nowMs: 0
                ),
                efficiencyStatus: efficiencyProjection?.status ?? .unavailable,
                estimatedRangeMeters: efficiencyProjection?.estimatedRangeMeters
            )
        )
    }

    static func resolveSecondaryMetrics(
        mode: MobileHorizonRideModeDto,
        isOperatingMissing: Bool,
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        efficiencyMetric: RideHorizonSummaryMetric,
        lastMetric: RideHorizonSummaryMetric
    ) -> [RideHorizonSummaryMetric] {
        guard mode != .unavailable else { return [tripMetric] }
        if isOperatingMissing {
            return [tripMetric]
                + [efficiencyMetric, lastMetric].map {
                    RideHorizonSummaryMetric(
                        label: $0.label, value: "—", unit: "",
                        accessibilityValue: pevLocalizedText("ride.horizon.unavailable"))
                }
        }
        return mode == .balance
            ? [tripMetric, powerMetric, efficiencyMetric, lastMetric]
            : [tripMetric, efficiencyMetric, lastMetric]
    }

    private var secondarySummary: (mode: MobileHorizonRideModeDto, balance: Bool, metrics: [RideHorizonSummaryMetric]) {
        let mode = rideMode
        let chargePanel = isChargePanelActive
        let balance = mode == .balance && !chargePanel && !isOperatingMissing
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let efficiency = Self.resolveEfficiencyMetric(
            projection: efficiencyProjection,
            isStale: commonStale,
            useMetricUnits: useMetricUnits
        )
        let decision = rangeSlotDecision
        let range = rangeMetric(distanceUnit: distanceUnit, decision: decision)
        let lastMetric =
            (chargePanel && showEstimatedRange && !hasThermalWarning)
            ? RideHorizonSummaryMetric(
                label: pevLocalizedText("ride.horizon.range"),
                value: RideCockpitTelemetryFormatter.unavailablePlaceholder,
                unit: "",
                accessibilityValue: pevLocalizedText("ride.horizon.unavailable")
            )
            : RideHorizonSummaryMetric.rangeSlot(
                range: range,
                temperature: temperatureMetric,
                showEstimatedRange: showEstimatedRange,
                decision: decision
            )
        let summaryMode: MobileHorizonRideModeDto =
            (chargePanel || (isOperatingMissing && mode != .unavailable)) ? .drive : mode
        let metrics = Self.resolveSecondaryMetrics(
            mode: summaryMode,
            isOperatingMissing: isOperatingMissing,
            tripMetric: tripMetric,
            powerMetric: powerMetric,
            efficiencyMetric: efficiency,
            lastMetric: lastMetric
        )
        return (summaryMode, balance, metrics)
    }

    private func secondaryMetricsRow(compact: Bool) -> some View {
        let summary = secondarySummary
        let summaryMode = summary.mode
        let balance = summary.balance
        let metrics = summary.metrics
        let alignments = metrics.indices.map { index in
            HorizonPortraitLayout.summaryMetricAlignment(
                mode: summaryMode,
                index: index,
                dynamicTypeSize: dynamicTypeSize
            )
        }

        let row = secondaryMetricsContent(
            metrics: metrics,
            alignments: alignments,
            balance: balance,
            compact: compact
        )

        return summaryRowControl(row)
    }

    @ViewBuilder
    private func secondaryMetricsContent(
        metrics: [RideHorizonSummaryMetric],
        alignments: [HorizonPortraitLayout.ColumnAlignment],
        balance: Bool,
        compact: Bool
    ) -> some View {
        if usesLargeTextReflow {
            let columnCount = HorizonPortraitLayout.summaryMetricColumnCount(for: dynamicTypeSize)
            LazyVGrid(
                columns: Array(repeating: GridItem(.flexible(), spacing: 16), count: columnCount),
                alignment: .leading,
                spacing: 16
            ) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    summaryMetricColumn(
                        metric,
                        index: index,
                        alignment: alignments[index],
                        balance: balance,
                        compact: compact
                    )
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            HStack(alignment: .top, spacing: balance ? 6 : 8) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    summaryMetricColumn(
                        metric,
                        index: index,
                        alignment: alignments[index],
                        balance: balance,
                        compact: compact
                    )
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private func summaryMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        index: Int,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        balance: Bool,
        compact: Bool
    ) -> some View {
        if balance {
            balanceMetricColumn(metric, alignment: alignment, compact: compact)
                .accessibilityIdentifier("ride.horizon.metric.\(index)")
        } else {
            driveMetricColumn(metric, alignment: alignment, compact: compact)
                .accessibilityIdentifier("ride.horizon.metric.\(index)")
        }
    }

    static func resolveEfficiencyMetric(
        projection: MobileRideEfficiencyProjectionDto?,
        isStale: Bool,
        useMetricUnits: Bool
    ) -> RideHorizonSummaryMetric {
        let value: String
        let accessible: String
        var unit = ""
        if isStale || projection == nil || projection?.status == .unavailable {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if projection?.status == .recovering {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.recovering")
        } else if projection?.status == .learning {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if let projection {
            let hasSelectedTenths =
                (useMetricUnits ? projection.whPerKmTenths : projection.whPerMileTenths) != nil
            if hasSelectedTenths {
                let display = RideUnits.efficiencyDisplay(
                    whPerMileTenths: projection.whPerMileTenths ?? 0,
                    whPerKmTenths: projection.whPerKmTenths ?? 0,
                    useMetricUnits: useMetricUnits
                )
                let formatted = display.text
                value = formatted
                unit = display.unitSymbol
                let spokenUnit =
                    useMetricUnits
                    ? pevLocalizedText("ride.horizon.efficiency.wh_per_kilometer")
                    : pevLocalizedText("ride.horizon.efficiency.wh_per_mile")
                accessible = "\(formatted) \(spokenUnit)"
            } else {
                value = "—"
                accessible = pevLocalizedText("ride.horizon.unavailable")
            }
        } else {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.efficiency"),
            value: value,
            unit: unit,
            accessibilityValue: accessible
        )
    }

    private func rangeMetric(
        distanceUnit: String,
        decision: MobileHorizonRangeSlotDecisionDto
    ) -> RideHorizonSummaryMetric {
        if let learningMetric = RideHorizonSummaryMetric.learningRangeMetric(
            decision: decision,
            isLearning: efficiencyProjection?.status == .learning
        ) {
            return learningMetric
        }

        let value: String
        let accessible: String
        var showsEstimatedRange = false
        switch decision {
        case .showRange:
            if let meters = efficiencyProjection?.estimatedRangeMeters {
                let rounded = RideUnits.distanceText(
                    millimeters: Int64(meters) * 1_000,
                    unit: distanceUnit,
                    fractionDigits: 0
                )
                value = rounded
                showsEstimatedRange = true
                let spokenUnit =
                    useMetricUnits
                    ? pevLocalizedText("ride.horizon.range.kilometers")
                    : pevLocalizedText("ride.horizon.range.miles")
                accessible = pevLocalizedText("ride.horizon.range.approximately", rounded, spokenUnit)
            } else {
                value = "—"
                accessible = pevLocalizedText("ride.horizon.unavailable")
            }
        case .hideForThermalWarning, .learningEligible, .unavailable:
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.range"),
            value: value,
            unit: showsEstimatedRange ? distanceUnit : "",
            accessibilityValue: accessible
        )
    }

    private func balanceMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        compact: Bool
    ) -> some View {
        let labelSize = compact ? horizonMetricLabelSize * 0.8 : horizonMetricLabelSize
        let valueSize = compact ? horizonMetricValueSize * (22.0 / 28.0) : horizonMetricValueSize
        let unitSize = compact ? horizonMetricUnitSize * (12.0 / 14.0) : horizonMetricUnitSize
        let wrapsAtLargeText = HorizonPortraitLayout.summaryValueFlow(for: dynamicTypeSize) == .stacked
        return VStack(alignment: alignment.horizontal, spacing: compact ? 2 : 3) {
            Text(metric.label)
                .font(.system(size: labelSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                .lineLimit(wrapsAtLargeText ? 2 : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            Text(metric.value)
                .font(.system(size: valueSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-1.0)
                .foregroundStyle(RideHorizonTheme.instrumentIvory)
                .lineLimit(wrapsAtLargeText ? nil : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            if !metric.unit.isEmpty {
                Text(metric.unit)
                    .font(.system(size: unitSize, weight: .medium))
                    .tracking(-0.2)
                    .foregroundStyle(RideHorizonTheme.instrumentMuted)
                    .lineLimit(wrapsAtLargeText ? nil : 1)
                    .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.8)
                    .fixedSize(horizontal: false, vertical: wrapsAtLargeText)
            } else {
                Text(" ")
                    .font(.system(size: unitSize, weight: .medium))
                    .accessibilityHidden(true)
            }
        }
        .frame(maxWidth: .infinity, alignment: alignment.frame)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(metric.label)
        .accessibilityValue(metric.accessibilityValue)
    }

    private func driveMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        compact: Bool
    ) -> some View {
        let labelSize = compact ? horizonMetricLabelSize * 0.8 : horizonMetricLabelSize
        let valueSize = compact ? horizonMetricValueSize * (22.0 / 28.0) : horizonMetricValueSize
        let unitSize = compact ? horizonMetricUnitSize * (12.0 / 14.0) : horizonMetricUnitSize
        let wrapsAtLargeText = HorizonPortraitLayout.summaryValueFlow(for: dynamicTypeSize) == .stacked
        let inlineValue = formattedUnitValueText(
            value: metric.value,
            unit: metric.unit,
            valueSize: valueSize,
            unitSize: unitSize
        )
        .foregroundStyle(RideHorizonTheme.instrumentIvory)

        return VStack(alignment: alignment.horizontal, spacing: compact ? 3 : 5) {
            Text(metric.label)
                .font(.system(size: labelSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(RideHorizonTheme.instrumentMuted)
                .lineLimit(wrapsAtLargeText ? 2 : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            if wrapsAtLargeText {
                Text(metric.value)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
                    .foregroundStyle(RideHorizonTheme.instrumentIvory)
                    .lineLimit(nil)
                    .minimumScaleFactor(1)
                    .fixedSize(horizontal: false, vertical: true)

                if !metric.unit.isEmpty {
                    Text(metric.unit)
                        .font(.system(size: unitSize, weight: .medium))
                        .tracking(-0.2)
                        .foregroundStyle(RideHorizonTheme.instrumentMuted)
                        .lineLimit(nil)
                        .minimumScaleFactor(1)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                inlineValue
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
        }
        .frame(maxWidth: .infinity, alignment: alignment.frame)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(metric.label)
        .accessibilityValue(metric.accessibilityValue)
    }
}

private struct HorizonChargingArcView: View {
    let percent: Int
    let trackColor: Color
    let progressColor: Color

    var body: some View {
        GeometryReader { proxy in
            let w = max(proxy.size.width, 1)
            let h = max(proxy.size.height, 1)
            let scale = min(w / 390.0, h / 185.0)
            let radius = 150.0 * scale
            let arcEndY = 123.0 * scale
            let center = CGPoint(x: w * 0.5, y: arcEndY + 38.4057 * scale)
            let startDeg = 194.8395
            let endDeg = 345.1605
            let arc = Path { path in
                let steps = 48
                for step in 0...steps {
                    let t = Double(step) / Double(steps)
                    let deg = startDeg + (endDeg - startDeg) * t
                    let rad = deg * .pi / 180.0
                    let pt = CGPoint(x: center.x + radius * cos(rad), y: center.y + radius * sin(rad))
                    if step == 0 {
                        path.move(to: pt)
                    } else {
                        path.addLine(to: pt)
                    }
                }
            }
            HorizonChargeProgress(percent: percent) { fraction in
                ZStack {
                    arc.stroke(trackColor, style: StrokeStyle(lineWidth: max(2.5, 4 * scale), lineCap: .round))
                    if fraction > 0.001 {
                        arc.trimmedPath(from: 0, to: fraction)
                            .stroke(progressColor, style: StrokeStyle(lineWidth: max(3, 5 * scale), lineCap: .round))
                    }
                }
            }
        }
    }
}

struct HorizonPowerFlowReferenceLayout: Layout {
    let metrics: HorizonPortraitLayout.PortraitMetrics
    let showsStatusCaption: Bool

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (index, view) in subviews.enumerated() {
            let dims = view.dimensions(in: ProposedViewSize(width: bounds.width, height: nil))
            let y: CGFloat
            if index == 0 {
                y = metrics.lowerY(493) - dims[.firstTextBaseline]
            } else if index == 1 {
                y = metrics.lowerY(550) - dims[.firstTextBaseline]
            } else if showsStatusCaption {
                y = metrics.lowerY(582) - dims[.firstTextBaseline]
            } else {
                y = metrics.lowerY(577) - dims.height / 2
            }
            view.place(
                at: CGPoint(x: bounds.minX - (index == 1 ? metrics.x(1) : 0), y: bounds.minY + y),
                anchor: .topLeading,
                proposal: ProposedViewSize(width: dims.width, height: dims.height)
            )
        }
    }
}

private struct HorizonBaselineLayout: Layout {
    let anchorX: CGFloat
    let baselineY: CGFloat
    let horizontal: HorizonPortraitLayout.ColumnAlignment
    let maxWidth: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let subview = subviews.first else { return }
        let constrainedWidth = max(0, min(maxWidth, bounds.width))
        let dims = subview.dimensions(in: ProposedViewSize(width: constrainedWidth, height: nil))
        let size = CGSize(width: dims.width, height: dims.height)
        let baseline = dims[.firstTextBaseline]
        let x: CGFloat =
            switch horizontal {
            case .leading: bounds.minX + anchorX
            case .center: bounds.minX + anchorX - size.width / 2
            case .trailing: bounds.minX + anchorX - size.width
            }
        let y = bounds.minY + baselineY - baseline
        subview.place(at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(size))
    }
}

/// Geometric CutOut peach C emblem matching the Horizon mockup header.
private struct CutoutBrandMarkShape: Shape {
    func path(in rect: CGRect) -> Path {
        let scaleX = rect.width / 27.0
        let scaleY = rect.height / 24.0
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: x * scaleX, y: (y - 1.0) * scaleY)
        }
        var path = Path()
        path.move(to: pt(27, 1))
        path.addLine(to: pt(12, 1))
        path.addLine(to: pt(0, 13))
        path.addLine(to: pt(0, 25))
        path.addLine(to: pt(15, 25))
        path.addLine(to: pt(22, 18))
        path.addLine(to: pt(8, 18))
        path.addLine(to: pt(8, 15))
        path.addLine(to: pt(15, 8))
        path.addLine(to: pt(21, 8))
        path.closeSubpath()

        path.move(to: pt(27, 10))
        path.addLine(to: pt(12, 25))
        path.addLine(to: pt(20, 25))
        path.addLine(to: pt(27, 18))
        path.closeSubpath()
        return path
    }
}

/// Top cockpit bar styled for Horizon's dark night-sky backdrop.
public struct RideHorizonTopBar: View {
    let title: String
    let statusText: String
    let isWarning: Bool
    let isRecordingOrLive: Bool
    let inkColor: Color
    let logoColor: Color
    var onOpenDisplaySettings: (() -> Void)?
    var onOpenPhoneSettings: (() -> Void)?
    var onDisconnect: (() -> Void)?

    public init(
        title: String,
        statusText: String,
        isWarning: Bool = false,
        isRecordingOrLive: Bool = true,
        inkColor: Color = RideHorizonTheme.ink,
        logoColor: Color = RideHorizonTheme.peach,
        onOpenDisplaySettings: (() -> Void)? = nil,
        onOpenPhoneSettings: (() -> Void)? = nil,
        onDisconnect: (() -> Void)? = nil
    ) {
        self.title = title
        self.statusText = statusText
        self.isWarning = isWarning
        self.isRecordingOrLive = isRecordingOrLive
        self.inkColor = inkColor
        self.logoColor = logoColor
        self.onOpenDisplaySettings = onOpenDisplaySettings
        self.onOpenPhoneSettings = onOpenPhoneSettings
        self.onDisconnect = onDisconnect
    }

    public var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: 12) {
                CutoutBrandMarkShape()
                    .fill(logoColor)
                    .frame(width: 27, height: 24)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 19, weight: .bold))
                    .tracking(-0.3)
                    .foregroundStyle(inkColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(title)
            .accessibilityValue(statusText)
            .accessibilityIdentifier("dashboard.status.header")

            Spacer(minLength: 4)

            if let onOpenDisplaySettings {
                Button(action: onOpenDisplaySettings) {
                    Image(systemName: "slider.horizontal.3")
                        .font(.system(size: 18, weight: .medium))
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                .accessibilityIdentifier("ride.display.customize")
            }

            if let onOpenPhoneSettings {
                Button(action: onOpenPhoneSettings) {
                    Image(systemName: "gearshape")
                        .font(.system(size: 18, weight: .medium))
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("phone_control.settings"))
                .accessibilityIdentifier("ride.phone-control.settings")
            }

            if let onDisconnect {
                Button(action: onDisconnect) {
                    Image(systemName: "xmark")
                        .font(.system(size: 18, weight: .medium))
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.action.disconnect"))
                .accessibilityIdentifier("dashboard.disconnect")
            }
        }
        .padding(.leading, 23)
        .padding(.trailing, 11)
        .frame(minHeight: 44)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.top.navigation")
    }
}

extension RideHorizonCockpitView where Footer == EmptyView {
    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        rideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = nil,
        vehicleContext: String? = nil,
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        telemetry: TelemetrySnapshot? = nil,
        now: MonotonicMilliseconds? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        rangeLearningEligible: Bool = false,
        projection: MobileHeadroomTraceProjectionDto,
        isStale: Bool,
        warningTitle: String?,
        headroomLabel: String,
        headroomAccessibilityValue: String,
        headroomAccessibilityIdentifier: String = "euc.ride.headroom",
        batteryPercent: Int?,
        isBatteryEstimated: Bool,
        packVoltageText: String?,
        cellSpreadMillivolts: Int32?,
        batteryAccessibilityIdentifier: String = "ride.readings.open",
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        temperatureMetric: RideHorizonSummaryMetric,
        hasThermalWarning: Bool = false,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        showEstimatedRange: Bool = true,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        useMetricUnits: Bool = false,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        operatingProjection: MobileHorizonOperatingProjectionDto? = nil,
        chargePowerWattsText: String? = nil,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar
    ) {
        self.init(
            heroSpeed: heroSpeed,
            vehicleKind: vehicleKind,
            rideLayoutProjection: rideLayoutProjection,
            vehicleContext: vehicleContext,
            speedActionTitle: speedActionTitle,
            onSpeedAction: onSpeedAction,
            powerMilliwatts: powerMilliwatts,
            telemetry: telemetry,
            now: now,
            speedMmPerS: speedMmPerS,
            isCharging: isCharging,
            scenePreferences: scenePreferences,
            efficiencyProjection: efficiencyProjection,
            rangeLearningEligible: rangeLearningEligible,
            projection: projection,
            isStale: isStale,
            warningTitle: warningTitle,
            headroomLabel: headroomLabel,
            headroomAccessibilityValue: headroomAccessibilityValue,
            headroomAccessibilityIdentifier: headroomAccessibilityIdentifier,
            batteryPercent: batteryPercent,
            isBatteryEstimated: isBatteryEstimated,
            packVoltageText: packVoltageText,
            cellSpreadMillivolts: cellSpreadMillivolts,
            batteryAccessibilityIdentifier: batteryAccessibilityIdentifier,
            tripMetric: tripMetric,
            powerMetric: powerMetric,
            temperatureMetric: temperatureMetric,
            hasThermalWarning: hasThermalWarning,
            additionalTiles: additionalTiles,
            showSessionStrip: showSessionStrip,
            showEstimatedRange: showEstimatedRange,
            rideDistanceMillimetres: rideDistanceMillimetres,
            sessionPeaks: sessionPeaks,
            useMetricUnits: useMetricUnits,
            footpad: footpad,
            showsFootpads: showsFootpads,
            operatingProjection: operatingProjection,
            chargePowerWattsText: chargePowerWattsText,
            tilesAccessibilityIdentifier: tilesAccessibilityIdentifier,
            sessionStripAccessibilityIdentifier: sessionStripAccessibilityIdentifier,
            onOpenReadings: onOpenReadings,
            topBar: topBar,
            footer: { EmptyView() }
        )
    }
}
