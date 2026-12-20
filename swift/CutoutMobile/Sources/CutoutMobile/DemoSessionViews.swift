import CutoutMobileFFI
import Foundation
import SwiftUI

/// Catalog metadata for the six isolated Demo Mode vehicle profiles.
public enum DemoVehicleProfileCatalog {
    public static let allProfiles: [MobileDemoVehicleProfileDto] = [
        .electricUnicycle,
        .electricSkateboard,
        .vescBalanceBoard,
        .electricScooter,
        .electricBike,
        .electricMotorcycle,
    ]

    public static func displayName(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.title")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.title")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.title")
        case .electricScooter: pevLocalizedText("demo.profile.scooter.title")
        case .electricBike: pevLocalizedText("demo.profile.ebike.title")
        case .electricMotorcycle: pevLocalizedText("demo.profile.emoto.title")
        }
    }

    public static func subtitle(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: pevLocalizedText("demo.profile.euc.subtitle")
        case .vescBalanceBoard: pevLocalizedText("demo.profile.vesc.subtitle")
        case .electricSkateboard: pevLocalizedText("demo.profile.eskate.subtitle")
        case .electricScooter: pevLocalizedText("demo.profile.scooter.subtitle")
        case .electricBike: pevLocalizedText("demo.profile.ebike.subtitle")
        case .electricMotorcycle: pevLocalizedText("demo.profile.emoto.subtitle")
        }
    }

    public static func vehicleKind(for profile: MobileDemoVehicleProfileDto) -> MobileVehicleKindDto {
        switch profile {
        case .electricUnicycle: .electricUnicycle
        case .vescBalanceBoard: .onewheel
        case .electricSkateboard: .eskate
        case .electricScooter: .scooter
        case .electricBike: .ebike
        case .electricMotorcycle: .emoto
        }
    }

    public static func supportsHeadroom(for profile: MobileDemoVehicleProfileDto) -> Bool {
        profile != .electricSkateboard && profile != .electricBike
    }

    public static func accessibilityKey(for profile: MobileDemoVehicleProfileDto) -> String {
        switch profile {
        case .electricUnicycle: "euc"
        case .vescBalanceBoard: "vesc"
        case .electricSkateboard: "eskate"
        case .electricScooter: "scooter"
        case .electricBike: "ebike"
        case .electricMotorcycle: "emoto"
        }
    }
}

/// Picker section on Connect / Garage allowing riders to preview any demo vehicle profile.
public struct DevicePickerDemoSection: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var showsProfiles = false

    public let onSelectProfile: (MobileDemoVehicleProfileDto) -> Void

    public init(onSelectProfile: @escaping (MobileDemoVehicleProfileDto) -> Void) {
        self.onSelectProfile = onSelectProfile
    }

    public var body: some View {
        Button {
            showsProfiles = true
        } label: {
            HorizonFlatRow(title: "Try a demo") {
                Image(systemName: "play")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .frame(width: 22)
                    .accessibilityHidden(true)
            } trailing: {
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.picker.section")
        .sheet(isPresented: $showsProfiles) {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    HorizonScreenHeader(
                        style: .detail(onBack: { showsProfiles = false }),
                        title: pevLocalizedText("demo.section.title"),
                        subtitle: pevLocalizedText("demo.section.subtitle")
                    )
                    .padding(.horizontal, -20)

                    ForEach(DemoVehicleProfileCatalog.allProfiles, id: \.self) { profile in
                        let kind = DemoVehicleProfileCatalog.vehicleKind(for: profile)
                        let title = DemoVehicleProfileCatalog.displayName(for: profile)
                        let subtitle = DemoVehicleProfileCatalog.subtitle(for: profile)
                        let key = DemoVehicleProfileCatalog.accessibilityKey(for: profile)

                        Button {
                            showsProfiles = false
                            onSelectProfile(profile)
                        } label: {
                            HStack(spacing: 12) {
                                profileSummary(kind: kind, title: title, subtitle: subtitle)
                                startBadge
                            }
                            .padding(.horizontal, 4)
                            .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(title)
                        .accessibilityValue(subtitle)
                        .accessibilityAddTraits(.isButton)
                        .accessibilityIdentifier("demo.picker.profile.\(key)")
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 28)
            }
            .horizonScreenCanvas()
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            #if os(iOS)
                .toolbar(.hidden, for: .navigationBar)
            #endif
            .accessibilityIdentifier("demo.picker.profiles")
        }
    }

    private func profileSummary(kind: MobileVehicleKindDto, title: String, subtitle: String) -> some View {
        HStack(spacing: 12) {
            HorizonVehicleGlyph(horizonVehicle(for: kind))
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .fixedSize(horizontal: false, vertical: true)
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func horizonVehicle(for kind: MobileVehicleKindDto) -> HorizonVehicle {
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

    private var startBadge: some View {
        Text(pevLocalizedText("demo.action.start"))
            .font(.subheadline.weight(.bold))
            .foregroundStyle(RideHorizonTheme.bannerInk)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .frame(minHeight: 36)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(RideHorizonTheme.peach)
            )
    }
}

/// Compact inline strip shown inside real Ride and Tune headers while Demo Mode is active.
public struct DemoSessionHeaderStrip: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public let isParked: Bool
    public let onToggleParked: (() -> Void)?
    public let isCharging: Bool
    public let onToggleCharging: (() -> Void)?
    public let onInjectDropout: (() -> Void)?
    public let onExit: () -> Void

    public init(
        isParked: Bool = false,
        onToggleParked: (() -> Void)? = nil,
        isCharging: Bool = false,
        onToggleCharging: (() -> Void)? = nil,
        onInjectDropout: (() -> Void)? = nil,
        onExit: @escaping () -> Void
    ) {
        self.isParked = isParked
        self.onToggleParked = onToggleParked
        self.isCharging = isCharging
        self.onToggleCharging = onToggleCharging
        self.onInjectDropout = onInjectDropout
        self.onExit = onExit
    }

    public var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                stackedLayout
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        demoBadge
                        Spacer(minLength: 4)
                        controlsRow
                    }
                    HStack(spacing: 4) {
                        demoBadge
                        Spacer(minLength: 2)
                        compactControlsRow
                    }
                    stackedLayout
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 3)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.canvas)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(RideHorizonTheme.divider)
                .frame(height: 1)
                .accessibilityHidden(true)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("demo.strip")
    }

    private var demoBadge: some View {
        Text(pevLocalizedText("demo.badge"))
            .font(.caption2.weight(.black))
            .foregroundStyle(RideHorizonTheme.bannerInk)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(RideHorizonTheme.peach))
            .accessibilityLabel(pevLocalizedText("demo.accessibility.badge"))
            .accessibilityIdentifier("demo.badge")
    }

    private var controlsRow: some View {
        HStack(spacing: 8) {
            parkedButton
            chargingButton
            dropoutButton
            exitButton
        }
    }

    private var controlsWithoutExit: some View {
        HStack(spacing: 8) {
            parkedButton
            chargingButton
            dropoutButton
        }
    }

    private var compactControlsRow: some View {
        HStack(spacing: 4) {
            parkedButton(horizontalPadding: 5)
            chargingButton(horizontalPadding: 5)
            dropoutButton(horizontalPadding: 5)
            exitButton(horizontalPadding: 6)
        }
    }

    private var stackedLayout: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                demoBadge
                Spacer(minLength: 4)
                exitButton
            }
            controlsWithoutExit
        }
    }

    @ViewBuilder
    private var parkedButton: some View {
        parkedButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func parkedButton(horizontalPadding: CGFloat) -> some View {
        if let onToggleParked {
            Button(action: onToggleParked) {
                Label(
                    pevLocalizedText(isParked ? "demo.parked" : "demo.riding"),
                    systemImage: isParked ? "parkingsign.circle.fill" : "figure.rolling"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(isParked ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(isParked ? RideHorizonTheme.peach : RideHorizonTheme.secondaryButtonFill))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.parked")
        }
    }

    @ViewBuilder
    private var chargingButton: some View {
        chargingButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func chargingButton(horizontalPadding: CGFloat) -> some View {
        if let onToggleCharging {
            Button(action: onToggleCharging) {
                Label(
                    isCharging ? "Charging" : "Charge",
                    systemImage: isCharging ? "bolt.fill" : "bolt"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(isCharging ? RideHorizonTheme.bannerInk : RideHorizonTheme.ink)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(isCharging ? RideHorizonTheme.peach : RideHorizonTheme.secondaryButtonFill))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.charging")
        }
    }

    @ViewBuilder
    private var dropoutButton: some View {
        dropoutButton(horizontalPadding: 10)
    }

    @ViewBuilder
    private func dropoutButton(horizontalPadding: CGFloat) -> some View {
        if let onInjectDropout {
            Button(action: onInjectDropout) {
                Label(pevLocalizedText("demo.dropout"), systemImage: "antenna.radiowaves.left.and.right.slash")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .padding(.horizontal, horizontalPadding)
                    .frame(minHeight: 34)
                    .background(Capsule().fill(RideHorizonTheme.secondaryButtonFill))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("demo.dropout")
        }
    }

    private var exitButton: some View {
        exitButton(horizontalPadding: 10)
    }

    private func exitButton(horizontalPadding: CGFloat) -> some View {
        Button(action: onExit) {
            Text(pevLocalizedText("demo.exit"))
                .font(.caption.weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, horizontalPadding)
                .frame(minHeight: 34)
                .background(Capsule().fill(RideHorizonTheme.peach))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("demo.exit")
    }
}
