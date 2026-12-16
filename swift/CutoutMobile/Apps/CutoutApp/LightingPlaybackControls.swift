import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

enum LightingControlPage: String, CaseIterable {
    case color
    case effects
    case music

    var title: String {
        localizedAppText("lighting.page.\(rawValue)")
    }
}

/// Rust-owned MELK effect catalog adapted for SwiftUI layout and localization.
enum LightingPatternCatalog {
    struct Group: Equatable {
        let name: String
        let ids: [Int]
    }

    private static let patterns: [MobileMelkLightingPatternDto] = mobileMelkLightingPatternCatalog()
    private static let patternsByID: [Int: MobileMelkLightingPatternDto] = Dictionary(
        uniqueKeysWithValues: patterns.map { (Int($0.id), $0) }
    )

    /// Group membership is protocol metadata owned by Rust; this view only adapts it for layout.
    static let groups: [Group] = mobileMelkLightingEffectGroups().map { group in
        Group(name: group.name, ids: group.effectIds.map(Int.init))
    }

    static func name(for id: Int) -> String {
        guard let pattern = patternsByID[id] else {
            return "Unmapped effect \(id)"
        }
        return pattern.name
    }

    static func groupName(for name: String) -> String {
        let key =
            name
            .lowercased()
            .replacingOccurrences(of: " ", with: "_")
        return localizedAppText("lighting.effect.group.\(key)")
    }
}

/// Controller-local playback controls. Selecting a mode sends it immediately.
struct LightingPlaybackControls: View {
    let model: LightingRouteModel
    let page: LightingControlPage
    @State private var pattern = 1
    @State private var speed = 128.0
    @State private var musicEffect = 0
    @State private var sensitivity = 50.0
    @State private var selectedFamily = "Flow"

    private var activeFamily: LightingPatternCatalog.Group {
        LightingPatternCatalog.groups.first(where: { $0.name == selectedFamily })
            ?? LightingPatternCatalog.groups.first
            ?? LightingPatternCatalog.Group(name: "Basic", ids: Array(0...227))
    }

    private var quickPickIDs: [Int] { [1, 16, 22, 75] }
    private var protocolPatternIDs: [Int] { LightingPatternCatalog.groups.flatMap(\.ids).sorted() }
    private var selectedEffectID: Int? {
        guard case .effect(let activePattern, _) = model.requestedPlayback else { return nil }
        return Int(activePattern)
    }

    private let musicNames = [
        "lighting.music.effect.flow_flash",
        "lighting.music.effect.flash",
        "lighting.music.effect.rainbow",
        "lighting.music.effect.snake",
        "lighting.music.effect.rainbow_2",
        "lighting.music.effect.pulse",
        "lighting.music.effect.flow",
        "lighting.music.effect.pulse_2",
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if page == .effects {
                Label(localizedAppText("lighting.patterns"), systemImage: "sparkles")
                    .font(.headline)
                HorizonFlatRow(
                    title: localizedAppText("lighting.pattern_group"),
                    subtitle: LightingPatternCatalog.groupName(for: activeFamily.name)
                ) {
                    EmptyView()
                } trailing: {
                    Menu {
                        ForEach(LightingPatternCatalog.groups, id: \.name) { group in
                            Button {
                                selectedFamily = group.name
                            } label: {
                                if group.name == activeFamily.name {
                                    Label(LightingPatternCatalog.groupName(for: group.name), systemImage: "checkmark")
                                } else {
                                    Text(LightingPatternCatalog.groupName(for: group.name))
                                }
                            }
                        }
                    } label: {
                        modeChevronLabel
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityIdentifier("lighting.effect-family")
                }

                HorizonFlatRow(
                    title: localizedAppText("lighting.pattern")
                ) {
                    EmptyView()
                } trailing: {
                    Menu {
                        Section(localizedAppText("lighting.quick_picks")) {
                            ForEach(quickPickIDs, id: \.self) { id in
                                Button {
                                    selectPattern(id, speed: UInt8(speed))
                                } label: {
                                    if selectedEffectID == id {
                                        Label(LightingPatternCatalog.name(for: id), systemImage: "checkmark")
                                    } else {
                                        Text(LightingPatternCatalog.name(for: id))
                                    }
                                }
                                .disabled(!protocolPatternIDs.contains(id))
                                .accessibilityAddTraits(selectedEffectID == id ? .isSelected : [])
                                .accessibilityIdentifier("lighting.effect.\(id)")
                            }
                        }
                        Section(LightingPatternCatalog.groupName(for: activeFamily.name)) {
                            ForEach(activeFamily.ids, id: \.self) { id in
                                Button {
                                    selectPattern(id, speed: UInt8(speed))
                                } label: {
                                    if selectedEffectID == id {
                                        Label(LightingPatternCatalog.name(for: id), systemImage: "checkmark")
                                    } else {
                                        Text(LightingPatternCatalog.name(for: id))
                                    }
                                }
                                .accessibilityIdentifier("lighting.effect.\(id)")
                                .accessibilityAddTraits(selectedEffectID == id ? .isSelected : [])
                            }
                        }
                        Section(localizedAppText("lighting.patterns")) {
                            ForEach(LightingPatternCatalog.groups, id: \.name) { group in
                                Menu(LightingPatternCatalog.groupName(for: group.name)) {
                                    ForEach(group.ids, id: \.self) { id in
                                        Button(LightingPatternCatalog.name(for: id)) {
                                            selectedFamily = group.name
                                            selectPattern(id, speed: UInt8(speed))
                                        }
                                        .accessibilityIdentifier("lighting.effect.\(id)")
                                        .accessibilityAddTraits(selectedEffectID == id ? .isSelected : [])
                                    }
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 7) {
                            Text(
                                selectedEffectID.map { LightingPatternCatalog.name(for: $0) }
                                    ?? localizedAppText("lighting.pattern.choose")
                            )
                            .lineLimit(1)
                            modeChevronLabel
                        }
                        .foregroundStyle(RideHorizonTheme.peach)
                        .frame(minHeight: 44)
                    }
                    .accessibilityIdentifier("lighting.pattern")
                }

                HStack {
                    Label(localizedAppText("lighting.speed"), systemImage: "speedometer")
                        .foregroundStyle(RideHorizonTheme.ink)
                    Spacer()
                    Text(localizedAppText("lighting.percent", Int64(((255 - speed) * 100 / 255).rounded())))
                        .monospacedDigit()
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                Slider(
                    value: Binding(
                        get: { 255 - speed },
                        set: { speed = 255 - $0 }
                    ),
                    in: 0...255,
                    step: 1
                ) {
                    Text(localizedAppText("lighting.effect.speed"))
                } onEditingChanged: { editing in
                    if !editing, case .effect(let activePattern, _) = model.requestedPlayback,
                        Int(activePattern) == pattern
                    {
                        if !model.setEffectSpeed(UInt8(speed)),
                            case .effect(_, let currentSpeed) = model.requestedPlayback
                        {
                            speed = Double(currentSpeed)
                        }
                    }
                }
                .tint(RideHorizonTheme.peach)
                .accessibilityIdentifier("lighting.effect-speed")
                .accessibilityValue(
                    localizedAppText("lighting.percent_accessibility", Int64(((255 - speed) * 100 / 255).rounded()))
                )
                HStack {
                    Text(localizedAppText("lighting.slower"))
                    Spacer()
                    Text(localizedAppText("lighting.faster"))
                }
                .font(.caption)
                .foregroundStyle(RideHorizonTheme.mutedInk)
            } else {
                Label(localizedAppText("lighting.page.music"), systemImage: "waveform")
                    .font(.headline)
                Picker(
                    localizedAppText("lighting.music.effect"),
                    selection: Binding(
                        get: { musicEffect },
                        set: {
                            musicEffect = $0
                            applyMusic()
                        }
                    )
                ) {
                    ForEach(musicNames.indices, id: \.self) { index in
                        Text(localizedAppText(musicNames[index])).tag(index)
                    }
                }
                .pickerStyle(.menu)
                .accessibilityIdentifier("lighting.music-effect")
                HStack {
                    Label(localizedAppText("lighting.sensitivity"), systemImage: "mic")
                        .foregroundStyle(RideHorizonTheme.ink)
                    Spacer()
                    Text(localizedAppText("lighting.percent", Int64(sensitivity)))
                        .monospacedDigit()
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                Slider(value: $sensitivity, in: 0...100, step: 1) {
                    Text(localizedAppText("lighting.microphone_sensitivity"))
                } onEditingChanged: { editing in
                    if !editing, case .music = model.requestedPlayback { applyMusic() }
                }
                .tint(RideHorizonTheme.peach)
                .accessibilityIdentifier("lighting.music-sensitivity")
                HorizonSecondaryButton(localizedAppText("lighting.stop_music")) { model.stopMusic() }
                    .accessibilityIdentifier("lighting.stop-music")
            }
        }
        .disabled(!model.isReady)
        .onChange(of: model.requestedPlayback, initial: true) { _, playback in
            switch playback {
            case .effect(let selected, let selectedSpeed):
                pattern = Int(selected)
                speed = Double(selectedSpeed)
                if let group = LightingPatternCatalog.groups.first(where: { $0.ids.contains(Int(selected)) }) {
                    selectedFamily = group.name
                }
            case .music(let selected, let gain):
                musicEffect = Int(selected)
                sensitivity = Double(gain)
            case .solid:
                break
            }
        }
    }

    func selectPattern(_ id: Int, speed: UInt8) {
        pattern = id
        if let group = LightingPatternCatalog.groups.first(where: { $0.ids.contains(id) }) {
            selectedFamily = group.name
        }
        model.setPlayback(.effect(pattern: UInt8(id), speed: speed))
    }

    private func applyMusic() {
        model.setPlayback(.music(effect: UInt8(musicEffect), sensitivity: UInt8(sensitivity)))
    }

    private var modeChevronLabel: some View {
        Image(systemName: "chevron.up.chevron.down")
            .font(.caption.weight(.semibold))
            .foregroundStyle(RideHorizonTheme.peach)
    }
}
