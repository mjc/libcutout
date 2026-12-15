import CutoutMobile
import CutoutMobileFFI
import ImageIO
import Observation
import SwiftUI

#if canImport(UIKit)
    import UIKit
#elseif canImport(AppKit)
    import AppKit
#endif

/// Retained camera session state so ongoing media downloads and last-known clips
/// survive navigating back to More and returning.
@MainActor
@Observable
final class CameraRouteSessionModel {
    let adapter: CameraLocalNetworkAdapter
    let previewRenderer: CameraPreviewRenderer
    let controlModel: CameraControlModel
    let mediaModel: CameraMediaModel
    let discoveryModel: CameraDiscoveryModel

    var isVisible = false
    var previewErrorKey: String?
    var hasPreviouslyConnected = false
    var lastKnownMedia: [CameraMediaEvidence] = []
    @ObservationIgnored var previewStartTask: Task<Void, Never>?
    @ObservationIgnored private let annotateCapture: ((String, String) -> Void)?

    init(
        annotateCapture: ((String, String) -> Void)? = nil,
        recordMediaReference:
            ((String, CaptureGeneration, MobileCameraMediaProvenanceDto, URL) -> Void)? = nil,
        currentCaptureIdentity: (() -> (fileName: String, generation: CaptureGeneration)?)? = nil,
        sessionState: CutoutSessionStateHandle = CutoutSessionStateHandle()
    ) {
        self.annotateCapture = annotateCapture
        let adapter = CameraLocalNetworkAdapter(sessionState: sessionState)
        self.adapter = adapter
        self.previewRenderer = CameraPreviewRenderer()
        self.controlModel = CameraControlModel(adapter: adapter, annotateCapture: annotateCapture)
        let mediaModel = CameraMediaModel(
            adapter: adapter,
            recordMediaReference: recordMediaReference,
            currentCaptureIdentity: currentCaptureIdentity
        )
        self.mediaModel = mediaModel
        self.discoveryModel = CameraDiscoveryModel(
            adapter: adapter,
            prepareForEvidenceRefresh: mediaModel.prepareForEvidenceRefresh,
            annotateCapture: annotateCapture
        )
    }

    func recordConnectionObservation() {
        if adapter.presentation.connection == .connected {
            hasPreviouslyConnected = true
        }
        if let evidence = adapter.readOnlyEvidence, evidence.isMediaListLoaded {
            lastKnownMedia = evidence.media
        }
    }

    func startPreview(saveTo url: URL?) {
        guard let uri = adapter.readOnlyEvidence?.movieRTSPURI else { return }

        discoveryModel.clearError()
        previewErrorKey = nil
        previewRenderer.reset()
        previewStartTask?.cancel()
        previewStartTask = Task { @MainActor in
            do {
                if let url {
                    try await adapter.startPreview(
                        uri: uri,
                        expectedAddress: discoveryModel.origin.address,
                        saveTo: url
                    )
                } else {
                    try await adapter.startPreview(uri: uri, expectedAddress: discoveryModel.origin.address)
                }
            } catch CameraReadOnlyRequestError.originMismatch {
                previewErrorKey = "camera.error.origin_mismatch"
            } catch {
                if !Task.isCancelled { previewErrorKey = "camera.error.read_failed" }
            }
        }
    }

    func previewOutputURL() -> URL {
        let directory =
            FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return directory.appendingPathComponent(
            "camera-preview-" + UUID().uuidString + ".h264"
        )
    }

    /// Pauses foreground preview and discovery when navigating away without cancelling
    /// active media downloads or invalidating the underlying transfer lifecycle.
    func pausePreviewWork() {
        discoveryModel.cancel()
        previewStartTask?.cancel()
        previewStartTask = nil
        adapter.stopPreview()
        previewRenderer.reset()
    }

    /// Stops all non-transfer work on backgrounding; active downloads are preserved.
    func stopForBackground() {
        pausePreviewWork()
        controlModel.cancelOutstandingWork()
        if mediaModel.downloadingMediaPath == nil {
            adapter.stop()
        }
    }
}

struct CameraRouteContainerView: View {
    let showsHeader: Bool
    let annotateCapture: ((String, String) -> Void)?
    @State private var ownedSession: CameraRouteSessionModel
    private let externalSession: CameraRouteSessionModel?
    @Environment(\.scenePhase) private var scenePhase

    private var session: CameraRouteSessionModel {
        externalSession ?? ownedSession
    }

    init(
        showsHeader: Bool = true,
        annotateCapture: ((String, String) -> Void)? = nil,
        recordMediaReference:
            ((String, CaptureGeneration, MobileCameraMediaProvenanceDto, URL) -> Void)? = nil,
        currentCaptureIdentity: (() -> (fileName: String, generation: CaptureGeneration)?)? = nil,
        sessionState: CutoutSessionStateHandle = CutoutSessionStateHandle(),
        routeSession: CameraRouteSessionModel? = nil
    ) {
        self.showsHeader = showsHeader
        self.annotateCapture = annotateCapture
        self.externalSession = routeSession
        _ownedSession = State(
            initialValue: routeSession
                ?? CameraRouteSessionModel(
                    annotateCapture: annotateCapture,
                    recordMediaReference: recordMediaReference,
                    currentCaptureIdentity: currentCaptureIdentity,
                    sessionState: sessionState
                )
        )
    }

    var body: some View {
        let session = self.session
        CameraRouteView(
            showsHeader: showsHeader,
            presentation: session.adapter.presentation,
            readOnlyEvidence: session.adapter.readOnlyEvidence,
            movieRTSPURI: session.adapter.readOnlyEvidence?.movieRTSPURI,
            mediaModel: session.mediaModel,
            isReading: session.discoveryModel.isReading,
            readErrorKey: session.discoveryModel.readErrorKey ?? session.previewErrorKey,
            recordingRequestKey: session.controlModel.recordingRequestKey,
            isRequestingRecording: session.controlModel.isRequestingRecording,
            supportsOnboardRecording: session.adapter.readOnlyEvidence?.supportsOnboardRecording ?? false,
            stillRequestKey: session.controlModel.stillRequestKey,
            isRequestingStill: session.controlModel.isRequestingStill,
            supportsStillCapture: session.adapter.readOnlyEvidence?.supportsStillCapture ?? false,
            savedFileURL: session.adapter.savedPreviewFileURL,
            previewRenderer: session.previewRenderer,
            hasPreviouslyConnected: session.hasPreviouslyConnected,
            lastKnownMedia: session.lastKnownMedia,
            loadEvidence: {
                session.previewErrorKey = nil
                _ = session.discoveryModel.load()
            },
            loadMedia: { _ = session.discoveryModel.loadMedia() },
            requestRecording: {
                session.controlModel.requestRecording(
                    address: session.discoveryModel.origin.address,
                    port: String(session.discoveryModel.origin.port),
                    start: $0
                )
            },
            requestStillCapture: {
                session.controlModel.requestStillCapture(
                    address: session.discoveryModel.origin.address,
                    port: String(session.discoveryModel.origin.port)
                )
            },
            startPreview: { session.startPreview(saveTo: nil) },
            savePreview: { session.startPreview(saveTo: session.previewOutputURL()) },
            stopPreview: session.adapter.stopPreview
        )
        .task {
            session.isVisible = true
            session.adapter.setPreviewConfigurationHandler { configuration in
                try session.previewRenderer.configure(configuration)
            }
            session.adapter.setPreviewFrameHandler { frame in
                do {
                    try await session.previewRenderer.enqueue(frame)
                    return true
                } catch CameraPreviewRendererError.missingParameterSets {
                    // The RTSP stream may begin with inter frames. Keep
                    // buffering until a random-access frame carries the
                    // codec configuration instead of killing the session.
                    return false
                }
            }
            session.adapter.start()
            session.recordConnectionObservation()
        }
        .onChange(of: session.adapter.networkRevision) { _, _ in
            guard session.isVisible, scenePhase == .active else { return }
            if session.adapter.isWiFiReady {
                session.previewErrorKey = nil
                _ = session.discoveryModel.connectIfNeeded(connection: session.adapter.presentation.connection)
            } else {
                session.discoveryModel.cancel()
            }
        }
        .onChange(of: session.adapter.presentation.connection) { _, connection in
            session.recordConnectionObservation()
            if session.isVisible, scenePhase == .active, connection == .connected {
                session.startPreview(saveTo: nil)
            }
        }
        .onChange(of: session.adapter.readOnlyEvidence) { _, _ in
            session.recordConnectionObservation()
        }
        .onChange(of: session.adapter.savedPreviewFileURL) { _, url in
            guard let url else { return }
            annotateCapture?("camera_preview_file", url.lastPathComponent)
        }
        .onDisappear {
            session.isVisible = false
            session.pausePreviewWork()
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background {
                session.stopForBackground()
            } else if phase == .active, session.isVisible {
                session.adapter.start()
                if session.adapter.isWiFiReady {
                    _ = session.discoveryModel.connectIfNeeded(connection: session.adapter.presentation.connection)
                }
            }
        }
    }
}

func cameraMediaLocalFileComponent(_ name: String) -> String {
    let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_."))
    let sanitized = name.unicodeScalars
        .map { allowed.contains($0) ? String($0) : "_" }
        .joined()
        .trimmingCharacters(in: .whitespacesAndNewlines)
    return sanitized.isEmpty || sanitized == "." || sanitized == ".." ? "media" : sanitized
}

struct CameraRouteView: View {
    @Environment(\.dismiss) private var dismiss
    let showsHeader: Bool
    let presentation: CameraPresentation
    let readOnlyEvidence: CameraReadOnlyEvidence?
    let movieRTSPURI: String?
    let mediaModel: CameraMediaModel
    let hasPreviewSource: Bool
    let isReading: Bool
    let readErrorKey: String?
    let recordingRequestKey: String?
    let isRequestingRecording: Bool
    let supportsOnboardRecording: Bool
    let stillRequestKey: String?
    let isRequestingStill: Bool
    let supportsStillCapture: Bool
    let savedFileURL: URL?
    let previewRenderer: CameraPreviewRenderer?
    let hasPreviouslyConnected: Bool
    let lastKnownMedia: [CameraMediaEvidence]
    let loadEvidence: (() -> Void)?
    let loadMedia: (() -> Void)?
    let requestRecording: ((Bool) -> Void)?
    let requestStillCapture: (() -> Void)?
    let startPreview: (() -> Void)?
    let savePreview: (() -> Void)?
    let stopPreview: (() -> Void)?

    init(
        showsHeader: Bool = true,
        presentation: CameraPresentation = .initial,
        readOnlyEvidence: CameraReadOnlyEvidence? = nil,
        movieRTSPURI: String? = nil,
        mediaModel: CameraMediaModel = CameraMediaModel(),
        isReading: Bool = false,
        readErrorKey: String? = nil,
        recordingRequestKey: String? = nil,
        isRequestingRecording: Bool = false,
        supportsOnboardRecording: Bool = false,
        stillRequestKey: String? = nil,
        isRequestingStill: Bool = false,
        supportsStillCapture: Bool = false,
        savedFileURL: URL? = nil,
        previewRenderer: CameraPreviewRenderer? = nil,
        hasPreviouslyConnected: Bool = false,
        lastKnownMedia: [CameraMediaEvidence] = [],
        loadEvidence: (() -> Void)? = nil,
        loadMedia: (() -> Void)? = nil,
        requestRecording: ((Bool) -> Void)? = nil,
        requestStillCapture: (() -> Void)? = nil,
        startPreview: (() -> Void)? = nil,
        savePreview: (() -> Void)? = nil,
        stopPreview: (() -> Void)? = nil
    ) {
        self.showsHeader = showsHeader
        self.presentation = presentation
        self.readOnlyEvidence = readOnlyEvidence
        self.movieRTSPURI = movieRTSPURI
        self.mediaModel = mediaModel
        self.hasPreviewSource = movieRTSPURI != nil
        self.isReading = isReading
        self.readErrorKey = readErrorKey
        self.recordingRequestKey = recordingRequestKey
        self.isRequestingRecording = isRequestingRecording
        self.supportsOnboardRecording = supportsOnboardRecording
        self.stillRequestKey = stillRequestKey
        self.isRequestingStill = isRequestingStill
        self.supportsStillCapture = supportsStillCapture
        self.savedFileURL = savedFileURL
        self.previewRenderer = previewRenderer
        self.hasPreviouslyConnected = hasPreviouslyConnected
        self.lastKnownMedia = lastKnownMedia
        self.loadEvidence = loadEvidence
        self.loadMedia = loadMedia
        self.requestRecording = requestRecording
        self.requestStillCapture = requestStillCapture
        self.startPreview = startPreview
        self.savePreview = savePreview
        self.stopPreview = stopPreview
    }

    private var isConnectionLost: Bool {
        guard presentation.connection != .connected else { return false }
        return hasPreviouslyConnected
            || !lastKnownMedia.isEmpty
            || mediaModel.downloadingMediaPath != nil
            || presentation.preview == .interrupted
            || presentation.preview == .stale
    }

    private var displayedLastKnownMedia: [CameraMediaEvidence] {
        if let readOnlyEvidence, readOnlyEvidence.isMediaListLoaded {
            return readOnlyEvidence.media
        }
        return lastKnownMedia
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                cameraCards
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .horizonScreenCanvas()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera.screen")
    }

    @ViewBuilder
    private var cameraCards: some View {
        HorizonScreenHeader(
            style: .detail(onBack: { dismiss() }),
            title: localizedAppText("navigation.section.camera"),
            subtitle: "Action camera · \(presentation.connection == .connected ? "Connected" : "Not connected")"
        )
        .padding(.horizontal, -20)
        if presentation.connection != .connected {
            CameraStatusCard(
                presentation: presentation,
                isReading: isReading,
                readErrorKey: readErrorKey,
                isConnectionLost: isConnectionLost,
                lastKnownMedia: displayedLastKnownMedia,
                mediaModel: mediaModel,
                loadEvidence: loadEvidence
            )
        }
        if presentation.connection == .connected {
            VStack(alignment: .leading, spacing: 14) {
                ZStack(alignment: .topLeading) {
                    if let previewRenderer, presentation.preview == .live || presentation.preview == .buffering {
                        CameraPreviewSurface(renderer: previewRenderer)
                    } else {
                        RoundedRectangle(cornerRadius: 16).fill(RideHorizonTheme.infoCardFill)
                    }
                    Text("Preview").font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.ink).padding(
                        12)
                }
                .aspectRatio(16.0 / 9.0, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 16))
                .accessibilityIdentifier("camera.preview.surface")
                HStack(alignment: .top) {
                    cameraMetric("Mode", value: "Video", peach: true)
                    Spacer(minLength: 4)
                    cameraMetric("Resolution", value: "4K")
                    Spacer(minLength: 4)
                    cameraMetric("Frame rate", value: "30 fps")
                }
                HorizonPrimaryButton("Record on camera", isEnabled: supportsOnboardRecording && !isRequestingRecording)
                {
                    requestRecording?(true)
                }
                .accessibilityIdentifier("camera.record")
            }
            if let readOnlyEvidence, readOnlyEvidence.isMediaListLoaded {
                let origin = mobileNovatekR3ProOrigin()
                NavigationLink {
                    CameraMediaDestinationView(
                        media: readOnlyEvidence.media,
                        address: origin.address,
                        port: String(origin.port),
                        supportsMediaThumbnails: readOnlyEvidence.supportsMediaThumbnails,
                        isOffline: false,
                        model: mediaModel
                    )
                } label: {
                    CameraMediaEntryRow(
                        title: localizedAppText("camera.media.title"),
                        subtitle: mediaRowSubtitle(count: readOnlyEvidence.media.count)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("camera.media.open")
            } else {
                Button {
                    loadMedia?()
                } label: {
                    CameraMediaEntryRow(
                        title: localizedAppText("camera.media.title"),
                        subtitle: mediaRowSubtitle(count: displayedLastKnownMedia.count)
                    )
                }
                .buttonStyle(.plain)
                .disabled(loadMedia == nil || isReading)
                .accessibilityIdentifier("camera.files.load")
            }
        }
    }

    private func cameraMetric(_ title: String, value: String, peach: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
            Text(value).font(.title3.bold()).foregroundStyle(peach ? RideHorizonTheme.peach : RideHorizonTheme.ink)
        }
    }

    private func mediaRowSubtitle(count: Int) -> String {
        if mediaModel.downloadingMediaPath != nil {
            return localizedAppText("camera.media.downloading")
        }
        if count == 0 {
            return localizedAppText("camera.evidence.metadata_only")
        }
        return localizedAppText("camera.media.clip_count", Int64(count))
    }
}

private struct CameraMediaEntryRow: View {
    let title: String
    let subtitle: String

    var body: some View {
        HorizonFlatRow(title: title, subtitle: subtitle) {
            Image(systemName: "camera").foregroundStyle(RideHorizonTheme.peach)
        } trailing: {
            Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk).accessibilityHidden(true)
        }
    }
}

private struct CameraMediaDestinationView: View {
    let media: [CameraMediaEvidence]
    let address: String
    let port: String
    let supportsMediaThumbnails: Bool
    let isOffline: Bool
    let model: CameraMediaModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(localizedAppText("camera.media.title"))
                        .font(.largeTitle.weight(.bold))
                        .foregroundStyle(RideHorizonTheme.ink)
                        .accessibilityHeading(.h1)
                    Text(
                        isOffline
                            ? localizedAppText("camera.media.last_known")
                            : localizedAppText("camera.media.clip_count", Int64(media.count))
                    )
                    .font(.subheadline)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                }

                CameraMediaEvidenceList(
                    media: media,
                    address: address,
                    port: port,
                    supportsMediaThumbnails: supportsMediaThumbnails,
                    isOffline: isOffline,
                    model: model
                )
                .padding(20)
                .cameraSurface(tint: RideHorizonTheme.peach)

                Button {
                    dismiss()
                } label: {
                    Text(localizedAppText("camera.media.return"))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("camera.media.return")
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .navigationTitle(localizedAppText("camera.media.title"))
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
        .accessibilityIdentifier("camera.media.screen")
    }
}

private struct CameraStatusCard: View {
    let presentation: CameraPresentation
    let isReading: Bool
    let readErrorKey: String?
    let isConnectionLost: Bool
    let lastKnownMedia: [CameraMediaEvidence]
    let mediaModel: CameraMediaModel
    let loadEvidence: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: isConnectionLost ? "wifi.exclamationmark" : "video.fill")
                    .foregroundStyle(
                        presentation.connection == .connected
                            ? RideHorizonTheme.mint
                            : (isConnectionLost ? RideHorizonTheme.amber : RideHorizonTheme.peach)
                    )
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(presentation.profileName ?? localizedAppText("camera.action_camera"))
                        .font(.headline)
                    Text(connectionTitle)
                        .font(.subheadline)
                        .foregroundStyle(
                            presentation.connection == .connected
                                ? RideHorizonTheme.mint
                                : (isConnectionLost ? RideHorizonTheme.amber : RideHorizonTheme.mutedInk)
                        )
                        .accessibilityIdentifier("camera.connection-state")
                }
            }

            if presentation.connection != .connected {
                if isConnectionLost {
                    Text(localizedAppText("camera.connection.lost_detail"))
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.ink)
                        .padding(14)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RideHorizonTheme.cardSurface, in: RoundedRectangle(cornerRadius: 16))
                        .accessibilityIdentifier("camera.connection.lost-detail")
                } else if readErrorKey == nil {
                    Text(connectionDetail)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }

                if let readErrorKey {
                    Text(localizedAppText(readErrorKey))
                        .font(.footnote)
                        .foregroundStyle(.red)
                }

                if let loadEvidence {
                    Button(action: loadEvidence) {
                        Label(
                            localizedAppText(
                                isReading
                                    ? "camera.origin.reading"
                                    : (isConnectionLost ? "camera.reconnect" : "camera.origin.read")
                            ),
                            systemImage: "arrow.triangle.2.circlepath"
                        )
                        .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(CameraPrimaryButtonStyle())
                    .tint(RideHorizonTheme.peach)
                    .foregroundStyle(RideHorizonTheme.bannerInk)
                    .disabled(isReading || presentation.connection.blocksReadOnlyDiscovery)
                    .accessibilityIdentifier("camera.connect")
                }

                if isConnectionLost
                    && (!lastKnownMedia.isEmpty || mediaModel.downloadingMediaPath != nil
                        || mediaModel.downloadedMediaURL != nil)
                {
                    let origin = mobileNovatekR3ProOrigin()
                    NavigationLink {
                        CameraMediaDestinationView(
                            media: lastKnownMedia,
                            address: origin.address,
                            port: String(origin.port),
                            supportsMediaThumbnails: false,
                            isOffline: true,
                            model: mediaModel
                        )
                    } label: {
                        CameraMediaEntryRow(
                            title: localizedAppText("camera.media.title"),
                            subtitle: localizedAppText("camera.media.last_known")
                        )
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("camera.media.last-known")
                }
            } else if let readErrorKey {
                Text(localizedAppText(readErrorKey))
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(20)
        .cameraSurface(tint: RideHorizonTheme.peach)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera.setup.card")
    }

    private var connectionTitle: String {
        if isConnectionLost {
            switch presentation.connection {
            case .wifiRequired:
                return localizedAppText("camera.connection.wifi_required")
            case .permissionRequired:
                return localizedAppText("camera.connection.permission_required")
            case .discovering:
                return localizedAppText("camera.connection.discovering")
            case .unsupported:
                return localizedAppText("camera.connection.unsupported")
            case .notConfigured, .connected:
                return localizedAppText("camera.connection.lost")
            }
        }
        switch presentation.connection {
        case .notConfigured: return localizedAppText("camera.connection.not_configured")
        case .permissionRequired: return localizedAppText("camera.connection.permission_required")
        case .wifiRequired: return localizedAppText("camera.connection.wifi_required")
        case .discovering: return localizedAppText("camera.connection.discovering")
        case .connected: return localizedAppText("camera.connection.connected")
        case .unsupported: return localizedAppText("camera.connection.unsupported")
        }
    }

    private var connectionDetail: String {
        switch presentation.connection {
        case .notConfigured:
            localizedAppText("camera.connection.detail.not_configured")
        case .permissionRequired:
            localizedAppText("camera.connection.detail.permission_required")
        case .wifiRequired:
            localizedAppText("camera.connection.detail.wifi_required")
        case .discovering:
            localizedAppText("camera.connection.detail.discovering")
        case .connected:
            localizedAppText("camera.connection.detail.connected")
        case .unsupported:
            localizedAppText("camera.connection.detail.unsupported")
        }
    }
}

private struct CameraMediaEvidenceList: View {
    private static let pageSize = 100
    @State private var page = 1

    let media: [CameraMediaEvidence]
    let address: String
    let port: String
    let supportsMediaThumbnails: Bool
    let isOffline: Bool
    let model: CameraMediaModel

    var body: some View {
        Group {
            if media.isEmpty {
                Text(localizedAppText("camera.evidence.metadata_only"))
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            } else {
                Text(localizedAppText("camera.evidence.media_title"))
                    .font(.subheadline.weight(.semibold))
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(media.prefix(page * Self.pageSize)) { media in
                        mediaRow(media)
                    }
                    if page * Self.pageSize < media.count {
                        Button {
                            page += 1
                        } label: {
                            Label(
                                localizedAppText("camera.evidence.media_load_more"),
                                systemImage: "ellipsis"
                            )
                        }
                        .buttonStyle(.bordered)
                    }
                }
                Text(localizedAppText("camera.evidence.media_local_only"))
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }

            if let mediaErrorKey = model.mediaErrorKey {
                Text(localizedAppText(mediaErrorKey))
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
            if let thumbnailErrorKey = model.thumbnailErrorKey {
                Text(localizedAppText(thumbnailErrorKey))
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        }
        .onChange(of: media) { _, _ in
            page = 1
        }
    }

    private func mediaRow(_ media: CameraMediaEvidence) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(media.name)
                        .font(.subheadline.monospaced())
                        .lineLimit(1)
                    Text(media.time)
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                Spacer(minLength: 8)
                if model.downloadingMediaPath == media.path {
                    HStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.small)
                        Button(action: model.cancelMediaDownload) {
                            Label(
                                localizedAppText("camera.evidence.media_cancel"),
                                systemImage: "xmark.circle"
                            )
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("camera.media.cancel.\(media.name)")
                    }
                } else {
                    Button {
                        model.downloadMedia(media, address: address, port: port)
                    } label: {
                        Label(
                            localizedAppText("camera.evidence.media_download"),
                            systemImage: "arrow.down.circle"
                        )
                    }
                    .buttonStyle(.bordered)
                    .disabled(isOffline)
                    .accessibilityIdentifier("camera.media.download.\(media.name)")
                }
            }
            if let downloadedMediaURL = model.downloadedMediaURL,
                model.downloadedMediaPath == media.path
            {
                HStack(spacing: 12) {
                    Text(localizedAppText("camera.evidence.media_saved"))
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    ShareLink(item: downloadedMediaURL) {
                        Label(
                            localizedAppText("camera.evidence.media_export"),
                            systemImage: "square.and.arrow.up"
                        )
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("camera.media.export.\(media.name)")
                }
            }
            if supportsMediaThumbnails && !isOffline {
                HStack(spacing: 10) {
                    if let data = model.thumbnailDataByPath[media.path] {
                        CameraThumbnailView(data: data)
                            .accessibilityLabel(localizedAppText("camera.evidence.thumbnail"))
                    }
                    if model.thumbnailPathInFlight == media.path {
                        ProgressView()
                            .controlSize(.small)
                    } else {
                        Button {
                            model.fetchThumbnail(media, address: address, port: port)
                        } label: {
                            Label(
                                localizedAppText("camera.evidence.thumbnail_request"),
                                systemImage: "photo"
                            )
                        }
                        .buttonStyle(.bordered)
                        .disabled(model.thumbnailPathInFlight != nil)
                        .accessibilityIdentifier("camera.media.thumbnail.\(media.name)")
                    }
                }
            }
        }
    }
}

private struct CameraThumbnailView: View {
    let data: Data

    var body: some View {
        if let image = cameraThumbnailImage(data: data) {
            Image(decorative: image, scale: 1, orientation: .up)
                .resizable()
                .scaledToFit()
                .frame(maxWidth: 160, maxHeight: 100)
                .clipShape(RoundedRectangle(cornerRadius: 8))
        } else {
            Image(systemName: "photo")
        }
    }
}

private func cameraThumbnailImage(data: Data) -> CGImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: 320,
    ]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
}

private struct CameraCaptureCard: View {
    let presentation: CameraPresentation
    let savedFileURL: URL?
    let previewRenderer: CameraPreviewRenderer?
    let hasPreviewSource: Bool
    let recordingRequestKey: String?
    let isRequestingRecording: Bool
    let supportsOnboardRecording: Bool
    let stillRequestKey: String?
    let isRequestingStill: Bool
    let supportsStillCapture: Bool
    let requestRecording: ((Bool) -> Void)?
    let requestStillCapture: (() -> Void)?
    let startPreview: (() -> Void)?
    let savePreview: (() -> Void)?
    let stopPreview: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(localizedAppText("camera.truth.title"))
                .font(.headline)

            if let previewRenderer, showsPreviewSurface {
                CameraPreviewSurface(renderer: previewRenderer)
                    .accessibilityIdentifier("camera.preview.surface")
            }

            if presentation.preview == .interrupted || presentation.preview == .stale {
                Text(localizedAppText("camera.connection.lost_detail"))
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.amber)
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RideHorizonTheme.cardSurface, in: RoundedRectangle(cornerRadius: 14))
            }

            CameraTruthRow(
                title: localizedAppText("camera.truth.preview"),
                value: previewText,
                systemImage: "play.rectangle"
            )
            CameraTruthRow(
                title: localizedAppText("camera.truth.recording"),
                value: recordingText,
                systemImage: "record.circle"
            )
            CameraTruthRow(
                title: localizedAppText("camera.truth.storage"),
                value: storageText,
                systemImage: "sdcard"
            )

            CameraRecordingControls(
                isConnected: presentation.connection == .connected,
                recordingRequestKey: recordingRequestKey,
                isRequestingRecording: isRequestingRecording,
                supportsOnboardRecording: supportsOnboardRecording,
                stillRequestKey: stillRequestKey,
                isRequestingStill: isRequestingStill,
                supportsStillCapture: supportsStillCapture,
                requestRecording: requestRecording,
                requestStillCapture: requestStillCapture
            )

            CameraPreviewControls(
                hasPreviewSource: hasPreviewSource,
                preview: presentation.preview,
                savedFileURL: savedFileURL,
                startPreview: startPreview,
                savePreview: savePreview,
                stopPreview: stopPreview
            )
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(20)
        .cameraSurface(tint: RideHorizonTheme.peach)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera.truth.card")
    }

    private var previewText: String {
        switch presentation.preview {
        case .stopped: localizedAppText("camera.preview.stopped")
        case .buffering: localizedAppText("camera.preview.buffering")
        case .live: localizedAppText("camera.preview.live")
        case .stale: localizedAppText("camera.preview.stale")
        case .interrupted: localizedAppText("camera.preview.interrupted")
        case .unavailable: localizedAppText("camera.preview.unavailable")
        }
    }

    private var recordingText: String {
        switch presentation.recording {
        case .unknown: localizedAppText("camera.recording.unknown")
        case .stopped: localizedAppText("camera.recording.stopped")
        case .recording: localizedAppText("camera.recording.active")
        }
    }

    private var storageText: String {
        switch presentation.storage {
        case .unknown: localizedAppText("camera.storage.unknown")
        case .present: localizedAppText("camera.storage.present")
        case .missing: localizedAppText("camera.storage.missing")
        case .error: localizedAppText("camera.storage.error")
        }
    }

    private var showsPreviewSurface: Bool {
        switch presentation.preview {
        case .stopped, .unavailable:
            false
        case .buffering, .live, .stale, .interrupted:
            true
        }
    }
}

private struct CameraRecordingControls: View {
    let isConnected: Bool
    let recordingRequestKey: String?
    let isRequestingRecording: Bool
    let supportsOnboardRecording: Bool
    let stillRequestKey: String?
    let isRequestingStill: Bool
    let supportsStillCapture: Bool
    let requestRecording: ((Bool) -> Void)?
    let requestStillCapture: (() -> Void)?

    var body: some View {
        if isConnected, let requestRecording {
            VStack(alignment: .leading, spacing: 8) {
                Divider()
                if supportsOnboardRecording {
                    HStack {
                        Button(action: { requestRecording(true) }) {
                            Label(
                                localizedAppText(
                                    isRequestingRecording
                                        ? "camera.recording.requesting" : "camera.recording.request_start"),
                                systemImage: isRequestingRecording ? "arrow.triangle.2.circlepath" : "record.circle"
                            )
                        }
                        .buttonStyle(CameraPrimaryButtonStyle())
                        .tint(RideHorizonTheme.peach)
                        .foregroundStyle(RideHorizonTheme.bannerInk)
                        .disabled(isRequestingRecording || isRequestingStill)
                        .accessibilityIdentifier("camera.recording.request-start")
                        Button(action: { requestRecording(false) }) {
                            Label(localizedAppText("camera.recording.request_stop"), systemImage: "stop.circle")
                        }
                        .buttonStyle(.bordered)
                        .disabled(isRequestingRecording || isRequestingStill)
                        .accessibilityIdentifier("camera.recording.request-stop")
                    }
                    if let recordingRequestKey {
                        Text(localizedAppText(recordingRequestKey))
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                } else {
                    Text(localizedAppText("camera.recording.unavailable"))
                        .font(.footnote)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                if let requestStillCapture {
                    if supportsStillCapture {
                        Button(action: requestStillCapture) {
                            Label(
                                localizedAppText(
                                    isRequestingStill ? "camera.still.requesting" : "camera.still.request"),
                                systemImage: isRequestingStill ? "arrow.triangle.2.circlepath" : "camera.shutter.button"
                            )
                        }
                        .buttonStyle(.bordered)
                        .disabled(isRequestingStill || isRequestingRecording)
                        .accessibilityIdentifier("camera.still.request")
                        if let stillRequestKey {
                            Text(localizedAppText(stillRequestKey))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    } else {
                        Text(localizedAppText("camera.still.unavailable"))
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }
            }
        }
    }
}

private struct CameraPreviewControls: View {
    let hasPreviewSource: Bool
    let preview: CameraPreviewPresentation
    let savedFileURL: URL?
    let startPreview: (() -> Void)?
    let savePreview: (() -> Void)?
    let stopPreview: (() -> Void)?

    var body: some View {
        if hasPreviewSource, let startPreview, let savePreview {
            VStack(alignment: .leading, spacing: 8) {
                Divider()
                HStack {
                    if preview == .stopped || preview == .interrupted {
                        Button(action: startPreview) {
                            Label(localizedAppText("camera.preview.start"), systemImage: "play.fill")
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("camera.preview.start")
                    } else if let stopPreview {
                        Button(action: stopPreview) {
                            Label(localizedAppText("camera.preview.stop"), systemImage: "stop.fill")
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("camera.preview.stop")
                    }
                    Button(action: savePreview) {
                        Label(localizedAppText("camera.preview.save"), systemImage: "arrow.down.to.line")
                    }
                    .buttonStyle(CameraPrimaryButtonStyle())
                    .tint(RideHorizonTheme.peach)
                    .foregroundStyle(RideHorizonTheme.bannerInk)
                    .accessibilityIdentifier("camera.preview.save")
                }

                Text(localizedAppText("camera.preview.saved_detail"))
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.mutedInk)

                if let savedFileURL {
                    HStack(spacing: 12) {
                        Text(savedFileURL.lastPathComponent)
                            .font(.footnote.monospaced())
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .accessibilityIdentifier("camera.preview.saved-file")
                        ShareLink(item: savedFileURL) {
                            Label(
                                localizedAppText("camera.preview.export"),
                                systemImage: "square.and.arrow.up"
                            )
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("camera.preview.export")
                    }
                }
            }
        }
    }
}

private struct CameraTruthRow: View {
    let title: String
    let value: String
    let systemImage: String

    var body: some View {
        Label {
            HStack {
                Text(title)
                Spacer(minLength: 12)
                Text(value)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
        } icon: {
            Image(systemName: systemImage)
                .accessibilityHidden(true)
        }
        .font(.subheadline)
        .accessibilityElement(children: .combine)
    }
}

extension View {
    fileprivate func cameraSurface(tint: Color) -> some View {
        self.background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 16))
    }
}

private struct CameraPrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline.weight(.bold))
            .foregroundStyle(RideHorizonTheme.bannerInk)
            .padding(.horizontal, 14)
            .frame(minHeight: 54)
            .frame(maxWidth: .infinity)
            .background(
                RideHorizonTheme.peach.opacity(configuration.isPressed ? 0.82 : 1),
                in: RoundedRectangle(cornerRadius: 14)
            )
    }
}

#Preview("Camera setup") {
    CameraRouteView()
}
