import CutoutMobileFFI
import Foundation
import SwiftUI

/// Connection action state for the fixed-size trailing slot on a garage vehicle card.
public enum GarageVehicleConnectionActionState: Equatable, Sendable {
    case connect
    case connecting
    case connected
    case saved
    case retry

    public var title: String {
        switch self {
        case .connect:
            pevLocalizedText("garage.action.connect")
        case .connecting:
            pevLocalizedText("garage.action.connecting")
        case .connected:
            pevLocalizedText("garage.action.connected")
        case .saved:
            pevLocalizedText("garage.action.saved")
        case .retry:
            pevLocalizedText("garage.action.retry")
        }
    }

    public var isActionable: Bool {
        self == .connect || self == .retry
    }
}

public func horizonVehicle(for kind: MobileVehicleKindDto) -> HorizonVehicle {
    switch kind {
    case .electricUnicycle: .euc
    case .onewheel: .onewheel
    case .eskate: .skateboard
    case .scooter: .scooter
    case .ebike: .ebike
    case .emoto: .emoto
    case .unknown: .euc
    }
}

/// Formats saved battery observation timestamps with explicit "Saved …" wording so
/// historical snapshots are never presented as live vehicle charge.
public enum GarageReadingAgeFormatter {
    private static let minuteMs: UInt64 = 60_000
    private static let hourMs: UInt64 = 3_600_000
    private static let dayMs: UInt64 = 86_400_000

    public static func ageText(
        observedAtMs: UInt64?,
        nowWallClockMs: UInt64
    ) -> String {
        guard let observedAtMs, observedAtMs > 0 else {
            return pevLocalizedText("garage.saved_earlier")
        }
        guard nowWallClockMs >= observedAtMs else {
            return pevLocalizedText("garage.saved_just_now")
        }
        let elapsedMs = nowWallClockMs - observedAtMs
        if elapsedMs < minuteMs {
            return pevLocalizedText("garage.saved_just_now")
        }
        if elapsedMs < hourMs {
            return pevLocalizedText("garage.saved_minutes_ago", Int64(elapsedMs / minuteMs))
        }
        if elapsedMs < dayMs {
            return pevLocalizedText("garage.saved_hours_ago", Int64(elapsedMs / hourMs))
        }
        return pevLocalizedText("garage.saved_days_ago", Int64(elapsedMs / dayMs))
    }

    public static func savedBatterySummary(
        batteryPercent: UInt8?,
        voltageMillivolts: UInt32?,
        observedAtMs: UInt64?,
        nowWallClockMs: UInt64
    ) -> (readingText: String, ageText: String)? {
        var parts = [String]()
        if let batteryPercent {
            parts.append("\(RideUnits.percentText(min(batteryPercent, 100)))%")
        }
        if let voltageMillivolts {
            parts.append(
                "\(RideUnits.voltageText(millivolts: voltageMillivolts, fractionDigits: 1)) \(RideUnits.voltageUnit)")
        }
        guard !parts.isEmpty else { return nil }
        return (
            readingText: parts.joined(separator: " · "),
            ageText: ageText(observedAtMs: observedAtMs, nowWallClockMs: nowWallClockMs)
        )
    }

    public static func odometerSummary(
        odometerMillimetres: UInt64?,
        speedUnit: String = RideUnits.speedUnit
    ) -> String? {
        guard let odometerMillimetres else { return nil }
        let unit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let value = RideUnits.distanceText(
            millimetres: odometerMillimetres,
            unit: unit,
            fractionDigits: 0
        )
        return pevLocalizedText("garage.odometer", value, unit)
    }
}

/// Vehicle class silhouette icon for saved garage cards.
public struct GarageVehicleSilhouette: View {
    public let vehicleKind: MobileVehicleKindDto

    public init(vehicleKind: MobileVehicleKindDto) {
        self.vehicleKind = vehicleKind
    }

    private var accentColor: Color {
        switch vehicleKind {
        case .onewheel:
            RideHorizonTheme.peach
        case .scooter:
            RideHorizonTheme.mint
        case .electricUnicycle, .eskate, .ebike, .emoto, .unknown:
            RideHorizonTheme.peach
        }
    }

    public var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            let stroke = max(2, side * 0.08)

            ZStack {
                RoundedRectangle(cornerRadius: side * 0.28, style: .continuous)
                    .fill(accentColor.opacity(0.14))

                switch vehicleKind {
                case .electricUnicycle:
                    ZStack {
                        Circle()
                            .stroke(accentColor, lineWidth: stroke)
                            .frame(width: side * 0.68, height: side * 0.68)
                        Circle()
                            .fill(accentColor)
                            .frame(width: side * 0.22, height: side * 0.22)
                    }
                case .onewheel:
                    ZStack {
                        Capsule()
                            .stroke(accentColor, lineWidth: stroke * 0.85)
                            .frame(width: side * 0.78, height: side * 0.28)
                        Circle()
                            .fill(RideHorizonTheme.canvas)
                            .frame(width: side * 0.38, height: side * 0.38)
                        Circle()
                            .stroke(accentColor, lineWidth: stroke)
                            .frame(width: side * 0.38, height: side * 0.38)
                    }
                case .scooter:
                    Path { path in
                        path.move(to: CGPoint(x: side * 0.28, y: side * 0.28))
                        path.addLine(to: CGPoint(x: side * 0.48, y: side * 0.68))
                        path.addLine(to: CGPoint(x: side * 0.72, y: side * 0.68))
                        path.move(to: CGPoint(x: side * 0.28, y: side * 0.28))
                        path.addLine(to: CGPoint(x: side * 0.40, y: side * 0.28))
                    }
                    .stroke(
                        accentColor,
                        style: StrokeStyle(lineWidth: stroke, lineCap: .round, lineJoin: .round)
                    )
                    .overlay {
                        Circle()
                            .stroke(accentColor, lineWidth: stroke * 0.8)
                            .frame(width: side * 0.18, height: side * 0.18)
                            .position(x: side * 0.26, y: side * 0.70)
                        Circle()
                            .stroke(accentColor, lineWidth: stroke * 0.8)
                            .frame(width: side * 0.18, height: side * 0.18)
                            .position(x: side * 0.74, y: side * 0.70)
                    }
                case .eskate:
                    ZStack {
                        Capsule()
                            .fill(accentColor)
                            .frame(width: side * 0.76, height: stroke * 1.15)
                        HStack(spacing: side * 0.30) {
                            Circle()
                                .stroke(accentColor, lineWidth: stroke * 0.8)
                                .frame(width: side * 0.18, height: side * 0.18)
                            Circle()
                                .stroke(accentColor, lineWidth: stroke * 0.8)
                                .frame(width: side * 0.18, height: side * 0.18)
                        }
                        .offset(y: side * 0.14)
                    }
                case .ebike:
                    Image(systemName: "bicycle")
                        .font(.system(size: side * 0.46, weight: .bold))
                        .foregroundStyle(accentColor)
                case .emoto:
                    Image(systemName: "bolt.circle.fill")
                        .font(.system(size: side * 0.48, weight: .bold))
                        .foregroundStyle(accentColor)
                case .unknown:
                    Image(systemName: "dot.radiowaves.left.and.right")
                        .font(.system(size: side * 0.44, weight: .bold))
                        .foregroundStyle(accentColor)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
        }
        .accessibilityHidden(true)
    }
}

/// Reusable garage card displaying saved vehicle identity, odometer, saved battery age,
/// fixed-height trailing connection slot, and a compact rename/remove menu.
public struct GarageVehicleCard: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let vehicle: MobileGarageVehicleDto
    public let actionState: GarageVehicleConnectionActionState
    public let nowWallClockMs: UInt64
    public let speedUnit: String
    public let isPrimary: Bool
    public let showsActionStatus: Bool
    public let subtitleOverride: String?
    public let onConnect: () -> Void
    public let onRename: (String?) -> Void
    public let onRemove: () -> Void
    public let onEdit: (() -> Void)?

    @State private var isRenameAlertPresented = false
    @State private var draftNickname = ""

    public init(
        vehicle: MobileGarageVehicleDto,
        actionState: GarageVehicleConnectionActionState,
        nowWallClockMs: UInt64 = UInt64(max(0, Date().timeIntervalSince1970 * 1_000)),
        speedUnit: String = RideUnits.speedUnit,
        isPrimary: Bool = false,
        showsActionStatus: Bool = true,
        subtitleOverride: String? = nil,
        onConnect: @escaping () -> Void,
        onRename: @escaping (String?) -> Void,
        onRemove: @escaping () -> Void,
        onEdit: (() -> Void)? = nil
    ) {
        self.vehicle = vehicle
        self.actionState = actionState
        self.nowWallClockMs = nowWallClockMs
        self.speedUnit = speedUnit
        self.isPrimary = isPrimary
        self.showsActionStatus = showsActionStatus
        self.subtitleOverride = subtitleOverride
        self.onConnect = onConnect
        self.onRename = onRename
        self.onRemove = onRemove
        self.onEdit = onEdit
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    private var trimmedNickname: String? {
        guard let raw = vehicle.nickname?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return nil
        }
        return raw
    }

    private var primaryTitle: String {
        trimmedNickname ?? vehicle.displayName
    }

    private var secondaryLine: String? {
        var parts = [String]()
        if let trimmedNickname, trimmedNickname != vehicle.displayName {
            parts.append(vehicle.displayName)
        }
        if let odometer = GarageReadingAgeFormatter.odometerSummary(
            odometerMillimetres: vehicle.lastOdometerMm,
            speedUnit: speedUnit
        ) {
            parts.append(odometer)
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private var batterySummary: (readingText: String, ageText: String)? {
        GarageReadingAgeFormatter.savedBatterySummary(
            batteryPercent: vehicle.lastBatteryPercent,
            voltageMillivolts: vehicle.lastVoltageMv,
            observedAtMs: vehicle.batteryObservedAtMs,
            nowWallClockMs: nowWallClockMs
        )
    }

    public var body: some View {
        let resolvedPalette = palette

        HStack(alignment: .center, spacing: 8) {
            Button(action: onConnect) {
                Group {
                    if dynamicTypeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(alignment: .center, spacing: 12) {
                                GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind).frame(
                                    width: 52, height: 52)
                                identityTextBlock(palette: resolvedPalette)
                            }
                            if showsActionStatus && !(onEdit != nil && actionState == .connect) {
                                trailingStatusBadge(palette: resolvedPalette)
                            }
                        }
                    } else {
                        HStack(alignment: .center, spacing: 12) {
                            GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind).frame(width: 52, height: 52)
                            identityTextBlock(palette: resolvedPalette)
                            if showsActionStatus && !(onEdit != nil && actionState == .connect) {
                                trailingStatusBadge(palette: resolvedPalette)
                            }
                            if onEdit != nil {
                                Image(systemName: "chevron.right")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .accessibilityHidden(true)
                            }
                        }
                    }
                }
                .padding(.vertical, 8)
                .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!actionState.isActionable)
            .accessibilityLabel("\(actionState.title), \(primaryTitle)")
            .accessibilityIdentifier("garage.connect.\(vehicle.platformIdentifier)")

            if let onEdit {
                Button(action: onEdit) {
                    Image(systemName: "pencil")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("garage.action.edit", primaryTitle))
                .accessibilityIdentifier("garage.edit.\(vehicle.platformIdentifier)")
                .padding(.trailing, 8)
            } else {
                optionsMenu
                    .padding(.trailing, 8)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .contextMenu {
            menuItems
        }
        .alert(pevLocalizedText("garage.rename.title"), isPresented: $isRenameAlertPresented) {
            TextField(pevLocalizedText("garage.rename.placeholder"), text: $draftNickname)
            Button(pevLocalizedText("garage.rename.save")) {
                let cleaned = draftNickname.trimmingCharacters(in: .whitespacesAndNewlines)
                onRename(cleaned.isEmpty ? nil : cleaned)
            }
            if trimmedNickname != nil {
                Button(pevLocalizedText("garage.rename.clear"), role: .destructive) {
                    onRename(nil)
                }
            }
            Button(pevLocalizedText("garage.rename.cancel"), role: .cancel) {}
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("garage.vehicle.\(vehicle.platformIdentifier)")
    }

    private func identityTextBlock(palette: RideCockpitPaletteTokens) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(primaryTitle)
                .font(.body.weight(.bold))
                .foregroundStyle(RideHorizonTheme.ink)
                .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
                .fixedSize(horizontal: false, vertical: true)
            if let line = subtitleOverride ?? secondaryLine {
                Text(line)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: true)
            }
            savedBatteryBlock(palette: palette)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func savedBatteryBlock(palette: RideCockpitPaletteTokens) -> some View {
        if let batterySummary {
            Text("\(batterySummary.readingText) · \(batterySummary.ageText)")
                .font(.caption.weight(.medium).monospacedDigit())
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("garage.battery.\(vehicle.platformIdentifier)")
        } else {
            Text(
                GarageReadingAgeFormatter.ageText(
                    observedAtMs: vehicle.lastConnectedAtMs > 0 ? vehicle.lastConnectedAtMs : nil,
                    nowWallClockMs: nowWallClockMs
                )
            )
            .font(.caption.weight(.medium))
            .foregroundStyle(RideHorizonTheme.mutedInk)
            .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
        }
    }

    @ViewBuilder
    private func trailingStatusBadge(palette: RideCockpitPaletteTokens) -> some View {
        switch actionState {
        case .connect:
            Image(systemName: "chevron.right")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
                .accessibilityHidden(true)
        case .connecting:
            HStack(spacing: 6) {
                ProgressView()
                    .controlSize(.small)
                    .tint(RideHorizonTheme.peach)
                    .accessibilityHidden(true)
                Text(actionState.title)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
            }
        case .connected, .saved:
            Text(actionState.title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(actionState == .connected ? RideHorizonTheme.mint : RideHorizonTheme.mutedInk)
        case .retry:
            Text(actionState.title)
                .font(.caption.weight(.bold))
                .foregroundStyle(RideHorizonTheme.peach)
        }
    }

    private var optionsMenu: some View {
        Menu {
            menuItems
        } label: {
            Image(systemName: "ellipsis.circle")
                .font(.title3)
                .foregroundStyle(.secondary)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(pevLocalizedText("garage.menu.label", primaryTitle))
        .accessibilityIdentifier("garage.menu.\(vehicle.platformIdentifier)")
    }

    @ViewBuilder
    private var menuItems: some View {
        Button {
            draftNickname = trimmedNickname ?? ""
            isRenameAlertPresented = true
        } label: {
            Label(pevLocalizedText("garage.action.rename"), systemImage: "pencil")
        }
        Button(role: .destructive, action: onRemove) {
            Label(pevLocalizedText("garage.action.remove"), systemImage: "trash")
        }
    }
}
