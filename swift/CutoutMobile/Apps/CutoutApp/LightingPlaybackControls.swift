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

    private let capabilities = mobileMelkLightingCapabilities()

    private var supportedPatternIDs: [Int] {
        var ids = capabilities.verifiedEffectIds.map(Int.init)
        if ids.isEmpty {
            ids = LightingPatternCatalog.groups.first?.ids ?? [1]
        }
        if !ids.contains(pattern) {
            ids.append(pattern)
        }
        return ids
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
                Picker(
                    localizedAppText("lighting.pattern"),
                    selection: Binding(
                        get: { pattern },
                        set: { selectPattern($0, speed: UInt8(speed)) }
                    )
                ) {
                    ForEach(supportedPatternIDs, id: \.self) { id in
                        Text(LightingPatternCatalog.name(for: id))
                            .tag(id)
                    }
                }
                .pickerStyle(.menu)
                .accessibilityIdentifier("lighting.pattern")

                HStack {
                    Label(localizedAppText("lighting.speed"), systemImage: "speedometer")
                    Spacer()
                    Text(localizedAppText("lighting.percent", Int64(((255 - speed) * 100 / 255).rounded())))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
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
                if capabilities.controllerMicrophone {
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
                        Spacer()
                        Text(localizedAppText("lighting.percent", Int64(sensitivity)))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                    Slider(value: $sensitivity, in: 0...100, step: 1) {
                        Text(localizedAppText("lighting.microphone_sensitivity"))
                    } onEditingChanged: { editing in
                        if !editing, case .music = model.requestedPlayback { applyMusic() }
                    }
                    .tint(RideHorizonTheme.peach)
                    .accessibilityIdentifier("lighting.music-sensitivity")
                    Button(localizedAppText("lighting.stop_music")) { model.stopMusic() }
                        .buttonStyle(.bordered)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("lighting.stop-music")
                } else {
                    Text(localizedAppText("lighting.music.reference"))
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .accessibilityIdentifier("lighting.music-unavailable")
                }
            }
        }
        .disabled(!model.isReady)
        .padding(16)
        .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 16))
        .onChange(of: model.requestedPlayback, initial: true) { _, playback in
            switch playback {
            case .effect(let selected, let selectedSpeed):
                pattern = Int(selected)
                speed = Double(selectedSpeed)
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
        model.setPlayback(.effect(pattern: UInt8(id), speed: speed))
    }

    private func applyMusic() {
        model.setPlayback(.music(effect: UInt8(musicEffect), sensitivity: UInt8(sensitivity)))
    }
}
