import CutoutMobileFFI
import SwiftUI

/// A small track picker and native transport for the PEV app.
public struct SoundCloudPlayerView: View {
    @Environment(\.dismiss) private var dismiss
    let player: SoundCloudNativePlayer
    @State private var query = ""

    public init(player: SoundCloudNativePlayer) { self.player = player }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: pevLocalizedText("music.provider.soundcloud"),
                    subtitle: player.snapshot.track?.uploader ?? "Live player"
                )
                if let source = URL(string: "https://soundcloud.com") {
                    Link(destination: source) {
                        Image("SoundCloudLogo", bundle: .module)
                            .renderingMode(.original).resizable().scaledToFit().frame(width: 120, height: 15)
                            .padding(10).background(Color(red: 18 / 255, green: 18 / 255, blue: 18 / 255))
                    }
                    .accessibilityLabel(pevLocalizedText("music.provider.soundcloud"))
                }
                HStack(spacing: 10) {
                    TextField(pevLocalizedText("music.soundcloud.search"), text: $query)
                        .textFieldStyle(HorizonTextFieldStyle()).submitLabel(.search)
                        .onSubmit { player.search(query) }
                        .accessibilityIdentifier("music.soundcloud.search-field")
                    HorizonPrimaryButton(
                        pevLocalizedText("music.soundcloud.search"),
                        isEnabled: !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ) {
                        player.search(query)
                    }
                    .frame(maxWidth: 110).accessibilityIdentifier("music.soundcloud.search-button")
                }
                if let track = player.snapshot.track {
                    VStack(alignment: .leading, spacing: 10) {
                        HorizonSectionLabel("Now playing")
                        Text(track.title).font(.title3.bold()).foregroundStyle(RideHorizonTheme.ink)
                            .accessibilityIdentifier("music.soundcloud.current-title")
                        Text(track.uploader).foregroundStyle(RideHorizonTheme.mutedInk)
                        Text("\(player.elapsedSeconds / 60):\(String(format: "%02d", player.elapsedSeconds % 60))")
                            .monospacedDigit().foregroundStyle(RideHorizonTheme.ink)
                            .accessibilityIdentifier("music.soundcloud.elapsed").accessibilityValue(
                                String(player.elapsedSeconds))
                        if let url = URL(string: track.permalink) {
                            Link(pevLocalizedText("music.soundcloud.track_link"), destination: url)
                                .foregroundStyle(RideHorizonTheme.peach)
                        }
                        HStack(spacing: 24) {
                            control("music.previous", icon: "backward.end.fill", command: .previous)
                                .disabled(!player.snapshot.hasPrevious)
                            control(
                                player.snapshot.state == .playing || player.snapshot.state == .loading
                                    ? "music.pause" : "music.play",
                                icon: player.snapshot.state == .playing || player.snapshot.state == .loading
                                    ? "pause.fill" : "play.fill",
                                command: player.snapshot.state == .playing || player.snapshot.state == .loading
                                    ? .pause : .play
                            )
                            control("music.next", icon: "forward.end.fill", command: .next)
                                .disabled(!player.snapshot.hasNext)
                            if player.snapshot.state == .loading { ProgressView().tint(RideHorizonTheme.peach) }
                        }
                        .frame(maxWidth: .infinity).buttonStyle(.plain)
                    }
                    .padding(16).frame(maxWidth: .infinity, alignment: .leading)
                    .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 16))
                }
                if let error = player.errorText {
                    HorizonInfoBox(error).accessibilityIdentifier("music.soundcloud.error")
                }
                HorizonSectionLabel("Search results")
                if player.isSearching { ProgressView().tint(RideHorizonTheme.peach) }
                ForEach(player.tracks, id: \.urn) { track in
                    Button {
                        player.select(track)
                    } label: {
                        HorizonFlatRow(title: track.title, subtitle: track.uploader) {
                            Image(systemName: "music.note").foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Image(systemName: "play.fill").foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(track.title), \(track.uploader), \(pevLocalizedText("music.play"))")
                    .accessibilityIdentifier("music.soundcloud.track.\(track.urn)")
                }
            }
            .padding(.horizontal, 20).padding(.bottom, 24)
        }
        .horizonScreenCanvas()
        .accessibilityIdentifier("music.soundcloud.player")
    }

    private func control(_ label: String, icon: String, command: MobileSoundCloudCommand) -> some View {
        Button {
            player.command(command)
        } label: {
            Image(systemName: icon).frame(minWidth: 44, minHeight: 44)
        }
        .foregroundStyle(RideHorizonTheme.ink)
        .accessibilityLabel(pevLocalizedText(label))
        .accessibilityIdentifier("music.soundcloud.\(label)")
    }
}
