import CutoutMobileFFI
import Foundation
import SwiftUI

/// A small, reusable control surface for Ride and Map. It renders metadata only;
/// neither artwork nor an audio stream crosses the Rust ride boundary.
public struct MusicCompactPlayer: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    public let nowPlaying: MusicNowPlaying
    public let onCommand: (MobileMusicCommandDto) -> Void
    public let onOpenDetails: () -> Void
    public let onOpenSettings: () -> Void
    public let onDismiss: () -> Void
    @State private var accessibilityAnnouncementTracker = MusicAccessibilityAnnouncementTracker()

    public init(
        nowPlaying: MusicNowPlaying,
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onOpenDetails: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void,
        onDismiss: @escaping () -> Void = {}
    ) {
        self.nowPlaying = nowPlaying
        self.onCommand = onCommand
        self.onOpenDetails = onOpenDetails
        self.onOpenSettings = onOpenSettings
        self.onDismiss = onDismiss
    }

    public var body: some View {
        HStack(spacing: 8) {
            MusicTrackButton(nowPlaying: nowPlaying, action: onOpenDetails)
                .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            if let url = nowPlaying.spotifyContentURL {
                SpotifyContentLink(url: url)
            }
            MusicTransportControls(nowPlaying: nowPlaying, includesPrevious: false, onCommand: onCommand)
                .fixedSize(horizontal: true, vertical: false)
            if nowPlaying.playPauseCommand == nil && !nowPlaying.isCommandAvailable(.next)
                && nowPlaying.isCommandAvailable(.openProvider)
            {
                MusicPlayerIconButton(
                    systemImage: "arrow.up.forward.app",
                    label: pevLocalizedText("music.open_named_provider", nowPlaying.providerName),
                    action: { onCommand(.openProvider) },
                    accessibilityIdentifier: "music.open-provider"
                )
            }
        }
        .padding(.horizontal, 8)
        .frame(height: 44)
        .tint(RideHorizonTheme.peach)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("music.compact-player")
        .onChange(of: nowPlaying) { _, nowPlaying in
            guard let announcement = accessibilityAnnouncementTracker.next(for: nowPlaying) else {
                return
            }
            AccessibilityNotification.Announcement(announcement).post()
        }
    }
}

private struct MusicTrackButton: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let nowPlaying: MusicNowPlaying
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                MusicArtworkView(
                    artwork: nowPlaying.artwork,
                    size: 32,
                    cornerRadius: 6,
                    accessibilityLabel: nowPlaying.artworkAccessibilityLabel
                )
                .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    Text(dynamicTypeSize > .large ? nowPlaying.statusText ?? nowPlaying.title : nowPlaying.title)
                        .font(.subheadline.weight(.semibold))
                        .accessibilityIdentifier("music.now-playing-title")
                    if dynamicTypeSize <= .large {
                        let subtitle =
                            nowPlaying.statusText == nowPlaying.title
                            ? nowPlaying.artist : nowPlaying.statusText ?? nowPlaying.artist
                        if !subtitle.isEmpty {
                            Text(subtitle)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                .lineLimit(1)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(RideHorizonTheme.ink)
        // The compact title may truncate. Expose its complete metadata once as
        // the button value; the detail sheet honors the full Dynamic Type size.
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(pevLocalizedText("music.expand"))
        .accessibilityValue(nowPlaying.accessibilitySummary)
        .accessibilityIdentifier("music.expand")
    }
}

private struct MusicTransportControls: View {
    let nowPlaying: MusicNowPlaying
    var includesPrevious = true
    let onCommand: (MobileMusicCommandDto) -> Void

    var body: some View {
        HStack(spacing: 0) {
            if includesPrevious && nowPlaying.isCommandAvailable(.previous) {
                MusicPlayerIconButton(
                    systemImage: "backward.fill",
                    label: pevLocalizedText("music.previous"),
                    action: { onCommand(.previous) }
                )
            }
            if let command = nowPlaying.playPauseCommand {
                MusicPlayerIconButton(
                    systemImage: command == .pause ? "pause.fill" : "play.fill",
                    label: pevLocalizedText(command == .pause ? "music.pause" : "music.play"),
                    action: { onCommand(command) },
                    isProminent: true
                )
            }
            if nowPlaying.isCommandAvailable(.next) {
                MusicPlayerIconButton(
                    systemImage: "forward.fill",
                    label: pevLocalizedText("music.next"),
                    action: { onCommand(.next) }
                )
            }
        }
    }
}

private struct MusicPlayerIconButton: View {
    let systemImage: String
    let label: String
    let action: () -> Void
    var accessibilityIdentifier: String?
    var isProminent = false

    init(
        systemImage: String,
        label: String,
        action: @escaping () -> Void,
        accessibilityIdentifier: String? = nil,
        isProminent: Bool = false
    ) {
        self.systemImage = systemImage
        self.label = label
        self.action = action
        self.accessibilityIdentifier = accessibilityIdentifier
        self.isProminent = isProminent
    }

    var body: some View {
        if let accessibilityIdentifier, !accessibilityIdentifier.isEmpty {
            button.accessibilityIdentifier(accessibilityIdentifier)
        } else {
            button
        }
    }

    private var button: some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.body.weight(.semibold))
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .foregroundStyle(isProminent ? RideHorizonTheme.peach : RideHorizonTheme.ink)
                .frame(minWidth: 44, minHeight: 44)
                .background(
                    isProminent ? RideHorizonTheme.peach.opacity(0.12) : .clear,
                    in: Circle()
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

enum MusicSettingsPresentation {
    static func connectionActionTitle(
        provider: MobileMusicProviderDto,
        state: MobileMusicPlaybackStateDto?
    ) -> String {
        let key =
            state == .stale || state == .disconnected
            ? "music.reconnect_provider" : "music.connect_provider"
        return pevLocalizedText(key, provider.title)
    }

    static func showsReauthorize(
        provider: MobileMusicProviderDto,
        state: MobileMusicPlaybackStateDto?
    ) -> Bool {
        provider == .spotify && state == .unauthorized
    }
}

private struct MusicTimelineRow: View {
    let event: MobileMusicRideEventDto
    var isActive = false
    var onSelect: (() -> Void)?

    var body: some View {
        HStack(spacing: 12) {
            if let onSelect {
                Button(action: onSelect) {
                    rowContent
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityHint(pevLocalizedText("music.timeline.jump_hint"))
            } else {
                rowContent
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if let url = event.spotifyContentURL {
                SpotifyContentLink(url: url)
            }
            Text(
                Date(timeIntervalSince1970: Double(event.wallClockAtMs) / 1_000),
                style: .time
            )
            .font(.caption2.monospacedDigit())
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, isActive ? 10 : 0)
        .padding(.vertical, isActive ? 8 : 2)
        .background {
            if isActive {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(RideHorizonTheme.peach.opacity(0.14))
                    .overlay(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .stroke(RideHorizonTheme.peach.opacity(0.55), lineWidth: 1)
                    )
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

    private var rowContent: some View {
        HStack(spacing: 8) {
            if isActive {
                Image(systemName: "music.note")
                    .font(.caption.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(event.timelineItemTitle)
                    .font(isActive ? .subheadline.weight(.semibold) : .body)
                    .lineLimit(1)
                Text(event.timelineSubtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if isActive {
                Spacer(minLength: 4)
                Text(pevLocalizedText("music.timeline.playing_at_cursor"))
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(RideHorizonTheme.peach)
            }
        }
    }
}

/// An independent link keeps provider content accessible beside playback and ride metadata.
private struct SpotifyContentLink: View {
    let url: URL

    var body: some View {
        Link("Spotify", destination: url)
            .font(.caption)
            .frame(minHeight: 44)
            .accessibilityLabel(pevLocalizedText("music.spotify.content_link"))
            .accessibilityIdentifier("music.spotify-content-link")
    }
}

public struct MusicTimelineRows: View {
    public let events: [MobileMusicRideEventDto]
    public let activeEventIndex: Int?
    public let onSelectEvent: ((Int, MobileMusicRideEventDto) -> Void)?

    public init(
        events: [MobileMusicRideEventDto],
        activeEventIndex: Int? = nil,
        onSelectEvent: ((Int, MobileMusicRideEventDto) -> Void)? = nil
    ) {
        self.events = events.listeningHistoryEvents
        self.activeEventIndex = activeEventIndex
        self.onSelectEvent = onSelectEvent
    }

    public var body: some View {
        ForEach(Array(events.enumerated()), id: \.element.timelineID) { index, event in
            MusicTimelineRow(
                event: event,
                isActive: activeEventIndex == index,
                onSelect: onSelectEvent.map { handler in { handler(index, event) } }
            )
            .accessibilityIdentifier("music.timeline-row.\(index)")
        }
    }
}

public struct MusicExpandedPlayer: View {
    @Environment(\.dismiss) private var dismiss
    public let nowPlaying: MusicNowPlaying
    public let timeline: [MobileMusicRideEventDto]
    public let onCommand: (MobileMusicCommandDto) -> Void
    public let onOpenSettings: (() -> Void)?
    public let onDismissPlayer: (() -> Void)?
    private let settingsDestination: (() -> AnyView)?
    @State private var showsSettings = false

    public init(
        nowPlaying: MusicNowPlaying,
        timeline: [MobileMusicRideEventDto] = [],
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onOpenSettings: (() -> Void)? = nil,
        onDismissPlayer: (() -> Void)? = nil
    ) {
        self.nowPlaying = nowPlaying
        self.timeline = timeline.listeningHistoryEvents
        self.onCommand = onCommand
        self.onOpenSettings = onOpenSettings
        self.onDismissPlayer = onDismissPlayer
        self.settingsDestination = nil
    }

    /// Hosts Music Settings inside this player's own NavigationStack rather than
    /// dismissing into an external setup sheet.
    public init<SettingsContent: View>(
        nowPlaying: MusicNowPlaying,
        timeline: [MobileMusicRideEventDto] = [],
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onDismissPlayer: (() -> Void)? = nil,
        @ViewBuilder settingsContent: @escaping () -> SettingsContent
    ) {
        self.nowPlaying = nowPlaying
        self.timeline = timeline.listeningHistoryEvents
        self.onCommand = onCommand
        self.onOpenSettings = nil
        self.onDismissPlayer = onDismissPlayer
        self.settingsDestination = { AnyView(settingsContent()) }
    }

    public var body: some View {
        NavigationStack {
            List {
                Section {
                    HorizonScreenHeader(
                        style: .detail(onBack: { dismiss() }),
                        title: pevLocalizedText("music.expand"),
                        subtitle: "Live player · \(nowPlaying.providerName)"
                    )
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                }
                Section {
                    MusicExpandedHero(nowPlaying: nowPlaying)
                    if !nowPlaying.availableTransportCommands.isEmpty {
                        MusicTransportControls(nowPlaying: nowPlaying, onCommand: onCommand)
                            .frame(maxWidth: .infinity)
                    }
                    if let url = nowPlaying.spotifyContentURL {
                        Link(destination: url) {
                            Label(pevLocalizedText("music.spotify.content_link"), systemImage: "arrow.up.forward.app")
                        }
                        .accessibilityIdentifier("music.spotify-content-link")
                    } else if nowPlaying.isCommandAvailable(.openProvider) {
                        Button(action: { onCommand(.openProvider) }) {
                            Label(
                                pevLocalizedText("music.open_named_provider", nowPlaying.providerName),
                                systemImage: "arrow.up.forward.app"
                            )
                        }
                        .accessibilityIdentifier("music.open-provider")
                    } else {
                        Text(nowPlaying.providerName)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)
                if settingsDestination != nil || onOpenSettings != nil || onDismissPlayer != nil {
                    Section {
                        if settingsDestination != nil {
                            Button {
                                showsSettings = true
                            } label: {
                                Label(pevLocalizedText("music.settings.open"), systemImage: "gearshape")
                            }
                            .accessibilityIdentifier("music.open-settings")
                        } else if let onOpenSettings {
                            Button(action: onOpenSettings) {
                                Label(pevLocalizedText("music.settings.open"), systemImage: "gearshape")
                            }
                            .accessibilityIdentifier("music.open-settings")
                        }
                        if onDismissPlayer != nil {
                            Button(action: hidePlayer) {
                                Label(pevLocalizedText("music.hide"), systemImage: "eye.slash")
                            }
                            .accessibilityIdentifier("music.hide")
                        }
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                }
                if !timeline.isEmpty {
                    Section(pevLocalizedText("music.timeline.title")) {
                        MusicTimelineRows(events: timeline)
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas)
            .foregroundStyle(RideHorizonTheme.ink)
            .navigationTitle(pevLocalizedText("music.expand"))
            .navigationDestination(isPresented: $showsSettings) {
                if let settingsDestination {
                    settingsDestination()
                }
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button {
                        dismiss()
                    } label: {
                        Text(pevLocalizedText("music.done"))
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("music.done")
                }
            }
        }
        .tint(RideHorizonTheme.peach)
        .preferredColorScheme(.dark)
    }

    private func hidePlayer() {
        onDismissPlayer?()
        dismiss()
    }
}

/// Unified container that hosts the active provider player, disconnected
/// state, and Music Settings inside its own navigation stack when presented
/// as a sheet, or inside the caller's navigation stack when pushed.
public struct MusicPlayerHostView<SettingsContent: View, SoundCloudContent: View>: View {
    @Environment(\.dismiss) private var dismiss
    public let selectedProvider: MobileMusicProviderDto
    public let nowPlaying: MusicNowPlaying?
    public let timeline: [MobileMusicRideEventDto]
    public let onCommand: (MobileMusicCommandDto) -> Void
    public let onDismissPlayer: (() -> Void)?
    public let onDone: (() -> Void)?
    public let opensSettingsInitially: Bool
    public let usesOwnNavigationStack: Bool
    private let soundCloudContent: () -> SoundCloudContent
    private let settingsContent: (_ openPlayer: @escaping () -> Void) -> SettingsContent

    @State private var showsSettings: Bool

    public init(
        selectedProvider: MobileMusicProviderDto,
        nowPlaying: MusicNowPlaying?,
        timeline: [MobileMusicRideEventDto] = [],
        opensSettingsInitially: Bool = false,
        usesOwnNavigationStack: Bool = true,
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onDismissPlayer: (() -> Void)? = nil,
        onDone: (() -> Void)? = nil,
        @ViewBuilder soundCloudContent: @escaping () -> SoundCloudContent,
        @ViewBuilder settingsContent: @escaping (_ openPlayer: @escaping () -> Void) -> SettingsContent
    ) {
        self.selectedProvider = selectedProvider
        self.nowPlaying = nowPlaying
        self.timeline = timeline.listeningHistoryEvents
        self.opensSettingsInitially = opensSettingsInitially
        self.usesOwnNavigationStack = usesOwnNavigationStack
        self.onCommand = onCommand
        self.onDismissPlayer = onDismissPlayer
        self.onDone = onDone
        self.soundCloudContent = soundCloudContent
        self.settingsContent = settingsContent
        _showsSettings = State(initialValue: opensSettingsInitially)
    }

    public var body: some View {
        Group {
            if usesOwnNavigationStack {
                NavigationStack {
                    hostContent
                }
            } else {
                hostContent
            }
        }
        .tint(RideHorizonTheme.peach)
    }

    private var hostContent: some View {
        Group {
            if selectedProvider == .soundCloud {
                soundCloudContent()
                    .safeAreaInset(edge: .bottom) {
                        HorizonSecondaryButton(pevLocalizedText("music.settings.open")) {
                            showsSettings = true
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                        .background(RideHorizonTheme.canvas)
                        .accessibilityIdentifier("music.open-settings")
                    }
            } else if let nowPlaying {
                List {
                    Section {
                        MusicExpandedHero(nowPlaying: nowPlaying)
                        if !nowPlaying.availableTransportCommands.isEmpty {
                            MusicTransportControls(nowPlaying: nowPlaying, onCommand: onCommand)
                                .frame(maxWidth: .infinity)
                        }
                        if let url = nowPlaying.spotifyContentURL {
                            Link(destination: url) {
                                Label(
                                    pevLocalizedText("music.spotify.content_link"),
                                    systemImage: "arrow.up.forward.app"
                                )
                            }
                            .accessibilityIdentifier("music.spotify-content-link")
                        } else if nowPlaying.isCommandAvailable(.openProvider) {
                            Button(action: { onCommand(.openProvider) }) {
                                Label(
                                    pevLocalizedText("music.open_named_provider", nowPlaying.providerName),
                                    systemImage: "arrow.up.forward.app"
                                )
                            }
                            .accessibilityIdentifier("music.open-provider")
                        } else {
                            Text(nowPlaying.providerName)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                    Section {
                        Button {
                            showsSettings = true
                        } label: {
                            Label(pevLocalizedText("music.settings.open"), systemImage: "gearshape")
                        }
                        .accessibilityIdentifier("music.open-settings")
                        if let onDismissPlayer {
                            Button {
                                onDismissPlayer()
                                finish()
                            } label: {
                                Label(pevLocalizedText("music.hide"), systemImage: "eye.slash")
                            }
                            .accessibilityIdentifier("music.hide")
                        }
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                    if !timeline.isEmpty {
                        Section(pevLocalizedText("music.timeline.title")) {
                            MusicTimelineRows(events: timeline)
                        }
                        .listRowBackground(Color.clear)
                        .listRowSeparatorTint(RideHorizonTheme.divider)
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .background(RideHorizonTheme.canvas)
                .foregroundStyle(RideHorizonTheme.ink)
                .navigationTitle(pevLocalizedText("music.expand"))
            } else {
                List {
                    Section(selectedProvider.title) {
                        Text(pevLocalizedText("music.state.not_connected"))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .accessibilityIdentifier("music.player.not-connected")
                        if selectedProvider == .spotify {
                            Button(pevLocalizedText("music.play")) { onCommand(.play) }
                                .accessibilityIdentifier("music.play")
                        }
                        Button(pevLocalizedText("music.open_named_provider", selectedProvider.title)) {
                            onCommand(.openProvider)
                        }
                        .accessibilityIdentifier("music.open-provider")
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                    Section {
                        Button {
                            showsSettings = true
                        } label: {
                            Label(pevLocalizedText("music.settings.open"), systemImage: "gearshape")
                        }
                        .accessibilityIdentifier("music.open-settings")
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .background(RideHorizonTheme.canvas)
                .foregroundStyle(RideHorizonTheme.ink)
                .navigationTitle(pevLocalizedText("music.expand"))
            }
        }
        .navigationDestination(isPresented: $showsSettings) {
            settingsContent { showsSettings = false }
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        doneButton
                    }
                }
        }
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                doneButton
            }
        }
    }

    private func finish() {
        if let onDone {
            onDone()
        } else {
            dismiss()
        }
    }

    private var doneButton: some View {
        Button(action: finish) {
            Text(pevLocalizedText("music.done"))
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("music.done")
    }
}

public enum MusicHistoryFailureContext: Equatable, Sendable {
    case preferences
    case listeningHistory

    public var message: String {
        pevLocalizedText(self == .preferences ? "music.history.save_error" : "music.history.record_error")
    }
}

/// Configuration is separate from live playback. Bindings publish changes
/// directly to the app's persisted, Rust-owned settings instead of shadow state.
public struct MusicSettingsView: View {
    @Environment(\.dismiss) private var dismiss
    let nowPlaying: MusicNowPlaying?
    @Binding var selectedProvider: MobileMusicProviderDto
    @Binding var historyPolicy: MobileMusicHistoryPolicyDto
    let historyUnavailable: Bool
    let historySaveError: MobileRideMapError?
    let historyFailureContext: MusicHistoryFailureContext
    let onConnect: () -> Void
    let onAuthorizeSpotify: () -> Void
    let onDisconnectSpotify: (@MainActor () async -> Bool)?
    @State private var confirmsSpotifyDisconnect = false
    @State private var spotifyDisconnectFailed = false
    @State private var isDisconnectingSpotify = false
    let onPlaySoundCloud: (() -> Void)?
    let onOpenProvider: () -> Void
    let onOpenPlayer: (() -> Void)?

    public init(
        nowPlaying: MusicNowPlaying?,
        selectedProvider: Binding<MobileMusicProviderDto>,
        historyPolicy: Binding<MobileMusicHistoryPolicyDto>,
        historyUnavailable: Bool,
        historySaveError: MobileRideMapError?,
        historyFailureContext: MusicHistoryFailureContext = .listeningHistory,
        onConnect: @escaping () -> Void,
        onAuthorizeSpotify: @escaping () -> Void,
        onDisconnectSpotify: (@MainActor () async -> Bool)? = nil,
        onPlaySoundCloud: (() -> Void)? = nil,
        onOpenProvider: @escaping () -> Void,
        onOpenPlayer: (() -> Void)? = nil
    ) {
        self.nowPlaying = nowPlaying
        _selectedProvider = selectedProvider
        _historyPolicy = historyPolicy
        self.historyUnavailable = historyUnavailable
        self.historySaveError = historySaveError
        self.historyFailureContext = historyFailureContext
        self.onConnect = onConnect
        self.onAuthorizeSpotify = onAuthorizeSpotify
        self.onDisconnectSpotify = onDisconnectSpotify
        self.onPlaySoundCloud = onPlaySoundCloud
        self.onOpenProvider = onOpenProvider
        self.onOpenPlayer = onOpenPlayer
    }

    public var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: pevLocalizedText("music.settings.title"),
                    subtitle: "Live player"
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            Section(pevLocalizedText("music.provider.select")) {
                Picker(pevLocalizedText("music.provider.select"), selection: $selectedProvider) {
                    ForEach(MobileMusicProviderDto.allCases, id: \.self) { provider in
                        Text(provider.title).tag(provider)
                    }
                }
                .accessibilityIdentifier("music.provider-picker")
                .accessibilityValue(selectedProvider.title)
                providerRows
                if selectedProvider.profile.interface != .appHandoffOnly {
                    Button(
                        MusicSettingsPresentation.connectionActionTitle(
                            provider: selectedProvider, state: nowPlaying?.state
                        ), action: onConnect
                    )
                    .accessibilityIdentifier("music.connect-provider")
                }
                if MusicSettingsPresentation.showsReauthorize(
                    provider: selectedProvider,
                    state: nowPlaying?.state
                ) {
                    Button(pevLocalizedText("music.authorize_spotify"), action: onAuthorizeSpotify)
                        .accessibilityIdentifier("music.authorize-spotify")
                }
                if selectedProvider == .spotify, onDisconnectSpotify != nil {
                    Button(pevLocalizedText("music.spotify.disconnect"), role: .destructive) {
                        confirmsSpotifyDisconnect = true
                    }
                    .accessibilityIdentifier("music.disconnect-spotify")
                }
                if selectedProvider == .soundCloud, let onPlaySoundCloud {
                    Button(pevLocalizedText("music.soundcloud.choose_music"), action: onPlaySoundCloud)
                        .accessibilityIdentifier("music.soundcloud.choose-music")
                }
                Button(pevLocalizedText("music.open_named_provider", selectedProvider.title), action: onOpenProvider)
                    .accessibilityIdentifier("music.open-provider")
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            Section {
                Toggle(
                    pevLocalizedText("music.history.title"),
                    isOn: Binding(
                        get: { historyPolicy != .disabled },
                        set: { enabled in
                            historyPolicy = enabled ? .humanReadable : .disabled
                        }
                    )
                )
                .disabled(selectedProvider.profile.interface == .appHandoffOnly)
                .accessibilityIdentifier("music.history-toggle")
                Picker(pevLocalizedText("music.history.title"), selection: $historyPolicy) {
                    ForEach(MobileMusicHistoryPolicyDto.allCases, id: \.self) { policy in
                        MusicHistoryPolicyLabel(policy: policy).tag(policy)
                    }
                }
                .accessibilityIdentifier("music.history-picker")
                .accessibilityValue(historyPolicy.title)
                .disabled(selectedProvider.profile.interface == .appHandoffOnly)
                if let key = selectedProvider.profile.unavailableKey {
                    Text(pevLocalizedText(key))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .accessibilityIdentifier("music.history-provider-unavailable")
                }
                if historyUnavailable {
                    Label(pevLocalizedText("music.state.unavailable"), systemImage: "exclamationmark.triangle")
                        .accessibilityIdentifier("music.history-unavailable")
                }
                if historySaveError != nil {
                    Label(historyFailureContext.message, systemImage: "exclamationmark.triangle")
                        .accessibilityIdentifier("music.history-error")
                }
            } header: {
                Text(pevLocalizedText("music.history.title"))
            } footer: {
                Text(historyPolicy.explanation + " " + pevLocalizedText("music.history.privacy"))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            if let onOpenPlayer {
                Section {
                    Button(action: onOpenPlayer) {
                        Text(pevLocalizedText("music.open_player"))
                            .font(.headline.weight(.bold))
                            .foregroundStyle(RideHorizonTheme.ink)
                            .frame(maxWidth: .infinity, minHeight: 54)
                            .background(RideHorizonTheme.secondaryButtonFill, in: RoundedRectangle(cornerRadius: 14))
                    }
                    .accessibilityIdentifier("music.open-player")
                }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
        }
        .disabled(isDisconnectingSpotify)
        .confirmationDialog(
            pevLocalizedText("music.spotify.disconnect.title"),
            isPresented: $confirmsSpotifyDisconnect,
            titleVisibility: .visible
        ) {
            Button(pevLocalizedText("music.spotify.disconnect"), role: .destructive) {
                Task { @MainActor in
                    guard let onDisconnectSpotify else { return }
                    isDisconnectingSpotify = true
                    spotifyDisconnectFailed = !(await onDisconnectSpotify())
                    isDisconnectingSpotify = false
                }
            }
            Button(pevLocalizedText("music.cancel"), role: .cancel) {}
        } message: {
            Text(pevLocalizedText("music.spotify.disconnect.message"))
        }
        .alert(pevLocalizedText("music.spotify.disconnect.failed"), isPresented: $spotifyDisconnectFailed) {
            Button(pevLocalizedText("music.done"), role: .cancel) {}
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .preferredColorScheme(.dark)
        .navigationTitle(pevLocalizedText("music.settings.title"))
        .accessibilityIdentifier("music.settings.screen")
    }

    private var providerRows: some View {
        ForEach(MobileMusicProviderDto.allCases, id: \.self) { provider in
            providerRow(for: provider)
        }
    }

    private func providerRow(for provider: MobileMusicProviderDto) -> some View {
        let isSelected = selectedProvider == provider
        return Button {
            selectedProvider = provider
        } label: {
            HStack {
                Text(provider.title)
                    .foregroundStyle(.primary)
                Spacer()
                providerStatus(isSelected: isSelected)
            }
            .frame(minHeight: 36)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityIdentifier("music.provider.row.\(providerRowIdentifier(for: provider))")
    }

    private func providerRowIdentifier(for provider: MobileMusicProviderDto) -> String {
        switch provider {
        case .appleMusic: "apple-music"
        case .spotify: "spotify"
        case .soundCloud: "soundcloud"
        }
    }

    @ViewBuilder
    private func providerStatus(isSelected: Bool) -> some View {
        if isSelected {
            Text(
                nowPlaying?.state == .disconnected || nowPlaying?.state == .stale || nowPlaying == nil
                    ? pevLocalizedText("music.state.disconnected") : "Connected"
            )
            .foregroundStyle(RideHorizonTheme.peach)
            .accessibilityIdentifier("music.connection-status")
        } else {
            Text(pevLocalizedText("music.state.disconnected"))
                .foregroundStyle(RideHorizonTheme.peach)
        }
    }
}

private struct MusicExpandedHero: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let nowPlaying: MusicNowPlaying

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            MusicArtworkView(
                artwork: nowPlaying.artwork,
                size: 220,
                cornerRadius: 18,
                accessibilityLabel: nowPlaying.artworkAccessibilityLabel
            )
            .accessibilityHidden(true)
            .frame(maxWidth: .infinity, alignment: .center)
            VStack(alignment: .leading, spacing: 6) {
                Text(nowPlaying.title)
                    .font(.title2.weight(.bold))
                    .lineLimit(dynamicTypeSize.isAccessibilitySize ? nil : 2)
                if !nowPlaying.artist.isEmpty {
                    Text(nowPlaying.artist)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(dynamicTypeSize.isAccessibilitySize ? nil : 2)
                }
                if let status = nowPlaying.statusText, status != nowPlaying.title {
                    Text(status)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MusicArtworkView: View {
    let artwork: MusicArtwork?
    let size: CGFloat
    let cornerRadius: CGFloat
    let accessibilityLabel: String

    var body: some View {
        Group {
            if let image = artwork?.image {
                Image(decorative: image, scale: 1, orientation: .up)
                    .resizable()
                    .scaledToFill()
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: cornerRadius))
                    .accessibilityLabel(accessibilityLabel)
            } else {
                ZStack {
                    LinearGradient(
                        colors: [
                            Color(red: 0.18, green: 0.12, blue: 0.24), Color(red: 0.91, green: 0.39, blue: 0.31),
                            Color(red: 0.96, green: 0.64, blue: 0.42),
                        ], startPoint: .top, endPoint: .bottom)
                    Circle().fill(Color(red: 1, green: 0.82, blue: 0.49).opacity(0.9)).frame(width: size * 0.27).offset(
                        x: size * 0.20, y: size * 0.06
                    ).blur(radius: 0.5)
                    Image(systemName: "mountain.2.fill").resizable().scaledToFit().foregroundStyle(
                        Color(red: 0.19, green: 0.13, blue: 0.26)
                    ).frame(width: size * 0.9).offset(y: size * 0.34)
                }
                .frame(width: size, height: size)
                .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
                .accessibilityLabel(accessibilityLabel)
            }
        }
    }

}

private struct MusicHistoryPolicyLabel: View {
    let policy: MobileMusicHistoryPolicyDto

    var body: some View {
        Text(policy.title)
            .accessibilityIdentifier("music.history-policy.\(policy.musicAccessibilityIdentifier)")
    }
}

private struct MusicCompactPlayerFrameKey: EnvironmentKey {
    static let defaultValue: CGRect? = nil
}

extension EnvironmentValues {
    /// Floating native accessories can cover fixed layouts without changing their safe-area inset.
    public var musicCompactPlayerFrame: CGRect? {
        get { self[MusicCompactPlayerFrameKey.self] }
        set { self[MusicCompactPlayerFrameKey.self] = newValue }
    }
}

/// Shared primary-navigation composition for the compact player.
public struct MusicCompactPlayerInset<Trailing: View>: ViewModifier {
    @State private var accessoryFrame: CGRect?
    public let nowPlaying: MusicNowPlaying?
    public let isHidden: Bool
    public let onCommand: (MobileMusicCommandDto) -> Void
    public let onOpenDetails: () -> Void
    public let onOpenSettings: () -> Void
    public let onDismiss: () -> Void
    public let showsTrailingAccessory: Bool
    public let trailingAccessory: Trailing

    public func body(content: Content) -> some View {
        #if os(iOS)
            content
                .environment(\.musicCompactPlayerFrame, showsAccessory ? accessoryFrame : nil)
                .tabViewBottomAccessory(isEnabled: showsAccessory) {
                    HStack(spacing: 0) {
                        if showsPlayer { player }
                        if showsTrailingAccessory { trailingAccessory }
                    }
                    .frame(maxHeight: .infinity)
                    .onGeometryChange(for: CGRect.self) { proxy in
                        proxy.frame(in: .global)
                    } action: { frame in
                        accessoryFrame = frame.width > 0 && frame.height > 0 ? frame : nil
                    }
                }
                .onChange(of: showsAccessory) { _, isShown in
                    if !isShown { accessoryFrame = nil }
                }
        #else
            content.safeAreaInset(edge: .bottom, spacing: 0) {
                if showsAccessory {
                    HStack(spacing: 0) {
                        if showsPlayer { player }
                        if showsTrailingAccessory { trailingAccessory }
                    }
                }
            }
        #endif
    }

    private var showsAccessory: Bool { showsPlayer || showsTrailingAccessory }

    var showsPlayer: Bool {
        !isHidden && nowPlaying?.showsCompactPlayer == true
    }

    private var player: some View {
        Group {
            if let nowPlaying {
                MusicCompactPlayer(
                    nowPlaying: nowPlaying,
                    onCommand: onCommand,
                    onOpenDetails: onOpenDetails,
                    onOpenSettings: onOpenSettings,
                    onDismiss: onDismiss
                )
            }
        }
        .padding(.horizontal, 4)
    }
}

extension View {
    /// Attach to the primary TabView on iOS so playback stays above the system tab bar.
    public func musicCompactPlayer(
        nowPlaying: MusicNowPlaying?,
        isHidden: Bool,
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onOpenDetails: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void,
        onDismiss: @escaping () -> Void
    ) -> some View {
        musicCompactPlayer(
            nowPlaying: nowPlaying,
            isHidden: isHidden,
            onCommand: onCommand,
            onOpenDetails: onOpenDetails,
            onOpenSettings: onOpenSettings,
            onDismiss: onDismiss,
            showsTrailingAccessory: false,
            trailingAccessory: { EmptyView() }
        )
    }

    public func musicCompactPlayer<Trailing: View>(
        nowPlaying: MusicNowPlaying?,
        isHidden: Bool,
        onCommand: @escaping (MobileMusicCommandDto) -> Void,
        onOpenDetails: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void,
        onDismiss: @escaping () -> Void,
        showsTrailingAccessory: Bool,
        @ViewBuilder trailingAccessory: () -> Trailing
    ) -> some View {
        modifier(
            MusicCompactPlayerInset(
                nowPlaying: nowPlaying,
                isHidden: isHidden,
                onCommand: onCommand,
                onOpenDetails: onOpenDetails,
                onOpenSettings: onOpenSettings,
                onDismiss: onDismiss,
                showsTrailingAccessory: showsTrailingAccessory,
                trailingAccessory: trailingAccessory()
            )
        )
    }
}

#if DEBUG
    private struct MusicCompactPlayerPreview: View {
        let state: MobileMusicPlaybackStateDto

        var body: some View {
            MusicCompactPlayer(
                nowPlaying: MusicNowPlaying(
                    provider: .appleMusic,
                    state: state,
                    item: MobileMusicItemDto(
                        identifier: "preview-track",
                        title: "Everything In Its Right Place",
                        artist: "Radiohead"
                    ),
                    capabilities: .init(
                        previous: true,
                        play: true,
                        pause: true,
                        next: true,
                        openProvider: true
                    )
                ),
                onCommand: { _ in },
                onOpenDetails: {},
                onOpenSettings: {}
            )
            .padding(12)
            .frame(width: 360)
            .background(RideHorizonTheme.canvas)
        }
    }

    #Preview("Playing") {
        MusicCompactPlayerPreview(state: .playing)
    }

    #Preview("Paused") {
        MusicCompactPlayerPreview(state: .paused)
    }

    #Preview("Recovery") {
        MusicCompactPlayerPreview(state: .stale)
    }

    #Preview("Accessibility") {
        MusicCompactPlayerPreview(state: .playing)
            .environment(\.dynamicTypeSize, .accessibility3)
    }
#endif
