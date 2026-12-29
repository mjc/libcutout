import AVFoundation
import CoreImage
import CoreVideo
import CutoutMobile
import CutoutMobileFFI
import SwiftUI
import UniformTypeIdentifiers

struct RideVideoExportOptions: Equatable {
    var speed = true
    var headroom = true
    var battery = true
    var route = false

    var hasTelemetry: Bool { speed || headroom || battery }
}

@MainActor
struct RideVideoExportFrame: View {
    let cursor: MobileRideDetailCursorDto?
    let options: RideVideoExportOptions
    let points: [MobileShareRoutePointDto]
    let cursorIndex: MobileShareRouteCursorIndex?
    var sourceFrame: CGImage? = nil

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            RideHorizonTheme.canvas
            if let sourceFrame {
                Image(decorative: sourceFrame, scale: 1)
                    .resizable().scaledToFill().frame(width: 720, height: 1280).clipped()
            }
            VStack(alignment: .leading, spacing: 18) {
                HStack {
                    Text("CUTOUT")
                        .font(.system(size: 20, weight: .black, design: .rounded))
                        .tracking(3)
                    Spacer()
                    Text(cursor.map { RideUnits.durationText(milliseconds: $0.cursorElapsedMs) } ?? "—")
                        .font(.system(size: 22, weight: .semibold, design: .rounded).monospacedDigit())
                }
                Spacer()
                if options.route { routeMap.frame(height: 250) }
                VStack(alignment: .leading, spacing: 16) {
                    let readout = cursor.map { RideDetailSyncedTimelineView.readout(for: $0) }
                    if options.speed {
                        gauge(
                            localizedAppText("ride_video.speed").uppercased(),
                            value: readout?.speedText ?? "—")
                    }
                    if options.headroom {
                        gauge(
                            localizedAppText("ride_video.headroom").uppercased(),
                            value: readout?.headroomText ?? "—")
                    }
                    if options.battery {
                        gauge(localizedAppText("ride_video.battery").uppercased(), value: readout?.batteryText ?? "—")
                    }
                    if cursor?.inGap == true {
                        Text(localizedAppText("ride_video.gap").uppercased())
                            .font(.system(size: 18, weight: .bold)).foregroundStyle(.orange)
                    }
                }
                .padding(24)
                .background(.black.opacity(0.72), in: RoundedRectangle(cornerRadius: 26))
            }
            .padding(52)
        }
        .foregroundStyle(.white)
        .frame(width: 720, height: 1280)
    }

    private func gauge(_ title: String, value: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(.system(size: 18, weight: .bold)).tracking(1.4).foregroundStyle(.white.opacity(0.65))
            Spacer()
            Text(value).font(.system(size: 38, weight: .bold, design: .rounded).monospacedDigit())
        }
    }

    private var routeMap: some View {
        Canvas { context, size in
            guard points.count > 1 else { return }
            let coordinates = points.map { CGPoint(x: $0.longitudeDegrees, y: $0.latitudeDegrees) }
            let xs = coordinates.map(\.x)
            let ys = coordinates.map(\.y)
            guard let minX = xs.min(), let maxX = xs.max(), let minY = ys.min(), let maxY = ys.max() else { return }
            let dx = max(maxX - minX, 0.000_001)
            let dy = max(maxY - minY, 0.000_001)
            let scale = min((size.width - 36) / dx, (size.height - 36) / dy)
            let originX = (size.width - dx * scale) / 2
            let originY = (size.height - dy * scale) / 2
            var path = Path()
            var started = false
            for (index, point) in points.enumerated() {
                let p = CGPoint(
                    x: originX + (coordinates[index].x - minX) * scale,
                    y: size.height - originY - (coordinates[index].y - minY) * scale)
                if index == 0 || !point.connectedToPrevious {
                    path.move(to: p)
                    started = true
                } else if started {
                    path.addLine(to: p)
                }
            }
            context.stroke(
                path,
                with: .color(RideMapHorizonColors.warmApricotFill),
                style: StrokeStyle(lineWidth: 5, lineCap: .round, lineJoin: .round)
            )
            if let cursor,
                ShareRoutePrivacySettings.cursorIsRetained(cursor, by: cursorIndex),
                let latitudeE7 = cursor.latitudeE7,
                let longitudeE7 = cursor.longitudeE7
            {
                let marker = CGPoint(
                    x: originX + (Double(longitudeE7) / 10_000_000 - minX) * scale,
                    y: size.height - originY - (Double(latitudeE7) / 10_000_000 - minY) * scale)
                let rect = CGRect(x: marker.x - 9, y: marker.y - 9, width: 18, height: 18)
                context.fill(Path(ellipseIn: rect), with: .color(.white))
                context.stroke(Path(ellipseIn: rect), with: .color(RideMapHorizonColors.warmApricotFill), lineWidth: 4)
            }
        }
        .padding(16)
        .background(.black.opacity(0.72), in: RoundedRectangle(cornerRadius: 24))
    }
}

@MainActor
enum RideVideoExporter {
    static func render(
        handle: MobileRideDetailTimelineHandle,
        options: RideVideoExportOptions,
        points: [MobileShareRoutePointDto],
        isCancelled: @escaping @MainActor () -> Bool
    ) async throws -> URL {
        let count = Int(handle.videoFrameCount())
        guard count > 0, options.hasTelemetry else { throw ExportError.noFrames }
        let cursorIndex = options.route ? MobileShareRouteCursorIndex(points: points) : nil
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("ride-\(UUID().uuidString).mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let settings: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 720, AVVideoHeightKey: 1280,
        ]
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        do {
            guard writer.canAdd(input) else { throw ExportError.writerUnavailable }
            let attributes = CVPixelBufferCreationAttributes(
                pixelFormatType: CVPixelFormatType(rawValue: kCVPixelFormatType_32BGRA),
                size: CVImageSize(width: 720, height: 1280),
                compatibility: [.cgImage, .cgBitmapContext]
            )
            let receiver = writer.inputPixelBufferReceiver(for: input, pixelBufferAttributes: attributes)
            try writer.start()
            writer.startSession(atSourceTime: .zero)
            guard let pool = receiver.pixelBufferPool else { throw ExportError.writerUnavailable }
            for index in 0..<count {
                try Task.checkCancellation()
                guard !isCancelled() else { throw CancellationError() }
                guard let time = handle.videoFrameTimeUs(frameIndex: UInt32(index)),
                    let cursor = handle.videoFrame(presentationUs: time, rideOffsetMs: 0)
                else { throw ExportError.frameRender }
                let view = RideVideoExportFrame(
                    cursor: cursor, options: options, points: options.route ? points : [], cursorIndex: cursorIndex)
                let renderer = ImageRenderer(content: view)
                renderer.scale = 1
                guard let image = renderer.cgImage else { throw ExportError.frameRender }
                let frame = try makePixelBuffer(image, pool: pool)
                try await receiver.append(frame, with: CMTime(value: Int64(index), timescale: 15))
                await Task.yield()
            }
            receiver.finish()
            await writer.finishWriting()
            try Task.checkCancellation()
            guard !isCancelled() else { throw CancellationError() }
            guard writer.status == .completed else { throw writer.error ?? ExportError.finish }
            return url
        } catch {
            if writer.status == .writing { writer.cancelWriting() }
            try? FileManager.default.removeItem(at: url)
            throw error
        }
    }

    static func renderSelectedClip(
        sourceURL: URL,
        handle: MobileRideDetailTimelineHandle,
        rideOffsetMs: Int64,
        options: RideVideoExportOptions,
        points: [MobileShareRoutePointDto],
        isCancelled: @escaping @MainActor () -> Bool
    ) async throws -> URL {
        guard options.hasTelemetry else { throw ExportError.noFrames }
        let scoped = sourceURL.startAccessingSecurityScopedResource()
        defer { if scoped { sourceURL.stopAccessingSecurityScopedResource() } }
        let asset = AVURLAsset(url: sourceURL)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw ExportError.noFrames }
        let transform = try await track.load(.preferredTransform)
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(
            track: track,
            outputSettings: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
            ])
        guard reader.canAdd(output) else { throw ExportError.writerUnavailable }
        let provider = reader.outputProvider(for: output)
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("ride-clip-\(UUID().uuidString).mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: [
                AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 720, AVVideoHeightKey: 1280,
            ])
        do {
            guard writer.canAdd(input) else { throw ExportError.writerUnavailable }
            let attributes = CVPixelBufferCreationAttributes(
                pixelFormatType: CVPixelFormatType(rawValue: kCVPixelFormatType_32BGRA),
                size: CVImageSize(width: 720, height: 1280), compatibility: [.cgImage, .cgBitmapContext])
            let receiver = writer.inputPixelBufferReceiver(for: input, pixelBufferAttributes: attributes)
            try writer.start()
            try reader.start()
            guard let pool = receiver.pixelBufferPool else {
                throw reader.error ?? ExportError.writerUnavailable
            }
            let cursorIndex = options.route ? MobileShareRouteCursorIndex(points: points) : nil
            var firstPresentation: CMTime?
            var renderedCount = 0
            let ciContext = CIContext()
            while let sample = try await provider.next() {
                try Task.checkCancellation()
                guard !isCancelled() else { throw CancellationError() }
                let pts = sample.presentationTimeStamp
                guard pts.isNumeric else { throw ExportError.frameRender }
                if firstPresentation == nil {
                    firstPresentation = pts
                    writer.startSession(atSourceTime: .zero)
                }
                guard let firstPresentation else { throw ExportError.frameRender }
                let cgImage: CGImage = try sample.withUnsafeSampleBuffer { buffer in
                    guard let pixel = CMSampleBufferGetImageBuffer(buffer) else { throw ExportError.frameRender }
                    let sourceImage = CIImage(cvPixelBuffer: pixel).transformed(by: transform)
                    guard let image = ciContext.createCGImage(sourceImage, from: sourceImage.extent) else {
                        throw ExportError.frameRender
                    }
                    return image
                }
                let relativeUs = CMTimeConvertScale(
                    CMTimeSubtract(pts, firstPresentation), timescale: 1_000_000, method: .roundHalfAwayFromZero
                ).value
                guard relativeUs >= 0 else { throw ExportError.frameRender }
                let cursor = handle.videoFrame(presentationUs: UInt64(relativeUs), rideOffsetMs: rideOffsetMs)
                let view = RideVideoExportFrame(
                    cursor: cursor, options: options, points: options.route ? points : [],
                    cursorIndex: cursorIndex, sourceFrame: cgImage)
                let renderer = ImageRenderer(content: view)
                renderer.scale = 1
                guard let image = renderer.cgImage else { throw ExportError.frameRender }
                let buffer = try makePixelBuffer(image, pool: pool)
                let presentation = CMTimeSubtract(pts, firstPresentation)
                try await receiver.append(buffer, with: presentation)
                renderedCount += 1
                await Task.yield()
            }
            guard renderedCount > 0, reader.status == .completed else { throw reader.error ?? ExportError.noFrames }
            receiver.finish()
            await writer.finishWriting()
            guard !isCancelled(), writer.status == .completed else { throw writer.error ?? ExportError.finish }
            return url
        } catch {
            if writer.status == .writing { writer.cancelWriting() }
            reader.cancelReading()
            try? FileManager.default.removeItem(at: url)
            throw error
        }
    }

    private static func makePixelBuffer(_ image: CGImage, pool: CVMutablePixelBuffer.Pool) throws
        -> CVReadOnlyPixelBuffer
    {
        var buffer = try pool.makeMutablePixelBuffer()
        try buffer.accessUnsafeMutableRawPlaneBytes { planes in
            guard let plane = planes.first, let base = plane.bytes.baseAddress,
                let context = CGContext(
                    data: base, width: 720, height: 1280,
                    bitsPerComponent: 8, bytesPerRow: plane.properties.bytesPerRow,
                    space: CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
            else { throw ExportError.frameRender }
            context.draw(image, in: CGRect(x: 0, y: 0, width: 720, height: 1280))
        }
        return CVReadOnlyPixelBuffer(buffer)
    }

    enum ExportError: Error { case noFrames, writerUnavailable, frameRender, finish }
}

@MainActor
struct RideVideoExportSheet: View {
    @Environment(\.dismiss) private var dismiss
    let handle: MobileRideDetailTimelineHandle
    let routePoints: [MobileRideMapRouteDisplayPoint]
    let routeIsComplete: Bool
    let routeIsSimplified: Bool
    @State private var options = RideVideoExportOptions()
    @State private var routeRadiusM = ShareRoutePrivacySettings.defaultRadius
    @State private var hasUserEditedRouteRadius = false
    @State private var isHydratingRouteRadius = false
    @State private var exportTask: Task<Void, Never>?
    @State private var outputURL: URL?
    @State private var failure: String?
    @State private var exportGeneration = UUID()
    @State private var showingClipPicker = false
    @State private var selectedClipURL: URL?
    @State private var clipPreview: CGImage?
    @State private var clipOffsetMs: Int64 = 0
    @State private var previewTask: Task<Void, Never>?
    @State private var previewFraction = 0.0

    private var sharedPoints: [MobileShareRoutePointDto] {
        guard options.route, routeIsComplete else { return [] }
        let projection = ShareRoutePrivacySettings.project(routePoints, radiusM: routeRadiusM)
        return projection.geoJson == nil ? [] : projection.points
    }

    private var frameCount: Int { Int(handle.videoFrameCount()) }
    private var durationText: String { RideUnits.durationText(milliseconds: UInt64(frameCount * 1000 / 15)) }

    var body: some View {
        let previewPoints = sharedPoints
        let createDisabled =
            exportTask == nil
            && ((selectedClipURL == nil && frameCount == 0) || !options.hasTelemetry
                || (options.route && previewPoints.isEmpty))
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if selectedClipURL == nil {
                        VStack(alignment: .leading, spacing: 8) {
                            HorizonSectionLabel(localizedAppText("ride_video.length"))
                            HorizonFlatRow(title: localizedAppText("ride_video.recap")) {
                                EmptyView()
                            } trailing: {
                                Text(durationText)
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.peach)
                                    .monospacedDigit()
                            }
                            .accessibilityElement(children: .combine)
                            Text(localizedAppText("ride_video.format"))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }

                    VStack(alignment: .leading, spacing: 12) {
                        HorizonSectionLabel(localizedAppText("ride_video.clip"))
                        Button {
                            showingClipPicker = true
                        } label: {
                            HorizonFlatRow(
                                title: selectedClipURL?.lastPathComponent ?? localizedAppText("ride_video.choose_clip")
                            ) {
                                Image(systemName: "film")
                                    .foregroundStyle(RideHorizonTheme.peach)
                                    .accessibilityHidden(true)
                            } trailing: {
                                Image(systemName: "chevron.right")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .accessibilityHidden(true)
                            }
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("ride-video.choose-clip")

                        if selectedClipURL != nil {
                            VStack(alignment: .leading, spacing: 6) {
                                Text(localizedAppText("ride_video.offset"))
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                HorizonInputBox {
                                    HStack(spacing: 8) {
                                        TextField("ms", value: $clipOffsetMs, format: .number.grouping(.never))
                                            .multilineTextAlignment(.trailing)
                                            .foregroundStyle(RideHorizonTheme.ink)
                                            .accessibilityLabel(localizedAppText("ride_video.offset"))
                                        Text("ms")
                                            .foregroundStyle(RideHorizonTheme.mutedInk)
                                    }
                                    .frame(minHeight: 48)
                                }
                            }
                            Slider(value: $previewFraction, in: 0...1) { editing in
                                if !editing { refreshClipPreview() }
                            }
                            .tint(RideHorizonTheme.peach)
                            .accessibilityLabel(localizedAppText("ride_video.sample_preview"))
                            if let clipPreview {
                                Image(decorative: clipPreview, scale: 1)
                                    .resizable()
                                    .scaledToFit()
                                    .frame(maxHeight: 260)
                                    .clipShape(RoundedRectangle(cornerRadius: 12))
                                    .accessibilityLabel(localizedAppText("ride_video.sample_preview"))
                            }
                            HorizonSecondaryButton(
                                localizedAppText("ride_video.preview"),
                                isEnabled: exportTask == nil
                            ) {
                                refreshClipPreview()
                            }
                            Button(role: .destructive) {
                                cancelExport()
                                previewTask?.cancel()
                                selectedClipURL = nil
                                clipPreview = nil
                                failure = nil
                            } label: {
                                HorizonFlatRow(title: localizedAppText("ride_video.remove_clip")) {
                                    Image(systemName: "trash")
                                        .foregroundStyle(RideHorizonTheme.coral)
                                        .accessibilityHidden(true)
                                } trailing: {
                                    EmptyView()
                                }
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        HorizonSectionLabel(localizedAppText("ride_video.gauges"))
                        VStack(spacing: 0) {
                            gaugeToggleRow("ride_video.speed", isOn: $options.speed)
                            gaugeToggleRow("ride_video.headroom", isOn: $options.headroom)
                            gaugeToggleRow("ride_video.battery", isOn: $options.battery)
                            gaugeToggleRow("ride_video.route", isOn: $options.route, isDisabled: !routeIsComplete)
                        }

                        if options.route {
                            HorizonFlatRow(title: localizedAppText("ride_map.share_radius")) {
                                EmptyView()
                            } trailing: {
                                Picker(
                                    localizedAppText("ride_map.share_radius"),
                                    selection: Binding(
                                        get: { routeRadiusM },
                                        set: { radius in
                                            guard radius != routeRadiusM else { return }
                                            if !isHydratingRouteRadius {
                                                hasUserEditedRouteRadius = true
                                            }
                                            routeRadiusM = radius
                                        }
                                    )
                                ) {
                                    ForEach(ShareRoutePrivacySettings.radii, id: \.self) { radius in
                                        Text(ShareRoutePrivacySettings.formattedRadius(radius)).tag(radius)
                                    }
                                }
                                .labelsHidden()
                                .tint(RideHorizonTheme.peach)
                                .accessibilityLabel(localizedAppText("ride_map.share_radius"))
                                .accessibilityIdentifier("ride-video.route-radius")
                            }

                            Text(localizedAppText("ride_video.location_notice"))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                            if previewPoints.isEmpty {
                                Text(localizedAppText("ride_map.share_route_unavailable"))
                                    .font(.footnote)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            } else {
                                ShareRoutePreview(points: previewPoints)
                                    .frame(height: 136)
                                    .accessibilityLabel(localizedAppText("ride_map.share_preview"))
                            }
                            if routeIsSimplified && !previewPoints.isEmpty {
                                Text(localizedAppText("ride_map.share_simplified"))
                                    .font(.footnote)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                        if !routeIsComplete {
                            Text(localizedAppText("ride_map.share_route_incomplete"))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }

                    VStack(alignment: .leading, spacing: 14) {
                        HorizonInfoBox(localizedAppText("ride_video.privacy"))
                        if let failure {
                            Text(failure)
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.coral)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if let outputURL {
                            ShareLink(item: outputURL) {
                                Label(localizedAppText("ride_video.share"), systemImage: "square.and.arrow.up")
                                    .font(.headline.weight(.bold))
                                    .foregroundStyle(RideHorizonTheme.bannerInk)
                                    .frame(maxWidth: .infinity, minHeight: 56)
                                    .background(RideHorizonTheme.peach, in: RoundedRectangle(cornerRadius: 14))
                            }
                            .buttonStyle(.plain)
                        } else {
                            Button {
                                if exportTask != nil {
                                    cancelExport()
                                } else if selectedClipURL != nil {
                                    startClipExport()
                                } else {
                                    startExport()
                                }
                            } label: {
                                Group {
                                    if exportTask == nil {
                                        Label(
                                            localizedAppText(
                                                selectedClipURL == nil
                                                    ? "ride_video.create" : "ride_video.create_derivative"),
                                            systemImage: "video")
                                    } else {
                                        HStack(spacing: 8) {
                                            ProgressView()
                                                .tint(RideHorizonTheme.bannerInk)
                                            Text(localizedAppText("common.cancel"))
                                        }
                                    }
                                }
                                .font(.headline.weight(.bold))
                                .foregroundStyle(RideHorizonTheme.bannerInk)
                                .frame(maxWidth: .infinity, minHeight: 56)
                                .background(
                                    RideHorizonTheme.peach.opacity(createDisabled ? 0.45 : 1),
                                    in: RoundedRectangle(cornerRadius: 14)
                                )
                            }
                            .buttonStyle(.plain)
                            .disabled(createDisabled)
                            .accessibilityIdentifier("ride-video.create")
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas.ignoresSafeArea())
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            .horizonScreenCanvas()
            .navigationTitle(localizedAppText("ride_video.title"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                .scrollDismissesKeyboard(.interactively)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(localizedAppText("common.cancel")) { cancelAndClose() }
                }
            }
        }
        .onDisappear {
            cancelExport()
            previewTask?.cancel()
        }
        .task {
            let radius =
                (try? await ShareRoutePrivacySettings.loadDurableRadius()) ?? ShareRoutePrivacySettings.defaultRadius
            guard !hasUserEditedRouteRadius else { return }
            isHydratingRouteRadius = true
            routeRadiusM = radius
            isHydratingRouteRadius = false
        }
        .fileImporter(isPresented: $showingClipPicker, allowedContentTypes: [.movie], allowsMultipleSelection: false) {
            result in
            guard case .success(let urls) = result, let url = urls.first else { return }
            cancelExport()
            selectedClipURL = url
            previewFraction = 0
            clipOffsetMs = 0
            failure = nil
            refreshClipPreview()
        }
        .onChange(of: options) { _, _ in
            cancelExport()
            failure = nil
            refreshClipPreview()
        }
        .onChange(of: clipOffsetMs) { _, _ in
            cancelExport()
            refreshClipPreview()
        }
        .onChange(of: routeIsComplete) { _, complete in
            if !complete { options.route = false }
            cancelExport()
            refreshClipPreview()
        }
        .onChange(of: routeRadiusM) { _, _ in
            cancelExport()
            refreshClipPreview()
        }
    }

    private func gaugeToggleRow(
        _ labelKey: String,
        isOn: Binding<Bool>,
        isDisabled: Bool = false
    ) -> some View {
        HorizonFlatRow(title: localizedAppText(labelKey)) {
            EmptyView()
        } trailing: {
            Toggle(localizedAppText(labelKey), isOn: isOn)
                .labelsHidden()
                .tint(RideHorizonTheme.peach)
                .disabled(isDisabled)
        }
        .opacity(isDisabled ? 0.55 : 1)
    }

    private func startExport() {
        if exportTask != nil {
            cancelExport()
            return
        }
        failure = nil
        let generation = UUID()
        exportGeneration = generation
        exportTask = Task {
            do {
                let rendered = try await RideVideoExporter.render(
                    handle: handle,
                    options: options,
                    points: sharedPoints,
                    isCancelled: { Task.isCancelled }
                )
                guard generation == exportGeneration, !Task.isCancelled else {
                    try? FileManager.default.removeItem(at: rendered)
                    return
                }
                outputURL = rendered
            } catch is CancellationError {
                if generation == exportGeneration { failure = localizedAppText("ride_video.cancelled") }
            } catch {
                if generation == exportGeneration { failure = localizedAppText("ride_video.failed") }
            }
            if generation == exportGeneration { exportTask = nil }
        }
    }

    private func refreshClipPreview() {
        guard let selectedClipURL else { return }
        previewTask?.cancel()
        clipPreview = nil
        let fraction = previewFraction
        let offset = clipOffsetMs
        let previewOptions = options
        previewTask = Task {
            do {
                let scoped = selectedClipURL.startAccessingSecurityScopedResource()
                defer { if scoped { selectedClipURL.stopAccessingSecurityScopedResource() } }
                let asset = AVURLAsset(url: selectedClipURL)
                guard let track = try await asset.loadTracks(withMediaType: .video).first else {
                    throw RideVideoExporter.ExportError.noFrames
                }
                let range = try await track.load(.timeRange)
                let generator = AVAssetImageGenerator(asset: asset)
                generator.appliesPreferredTrackTransform = true
                generator.maximumSize = CGSize(width: 1280, height: 1280)
                generator.requestedTimeToleranceAfter = .zero
                generator.requestedTimeToleranceBefore = .positiveInfinity
                let position = CMTimeMultiplyByFloat64(range.duration, multiplier: fraction)
                let (cgImage, actualTime) = try await generator.image(at: CMTimeAdd(range.start, position))
                try Task.checkCancellation()
                let elapsed = CMTimeSubtract(actualTime, range.start)
                let relativeUs = CMTimeConvertScale(elapsed, timescale: 1_000_000, method: .roundHalfAwayFromZero)
                guard relativeUs.isNumeric else { throw RideVideoExporter.ExportError.frameRender }
                let cursor = handle.videoFrame(presentationUs: UInt64(max(0, relativeUs.value)), rideOffsetMs: offset)
                let frame = RideVideoExportFrame(
                    cursor: cursor, options: previewOptions,
                    points: sharedPoints,
                    cursorIndex: previewOptions.route ? MobileShareRouteCursorIndex(points: sharedPoints) : nil,
                    sourceFrame: cgImage)
                let renderer = ImageRenderer(content: frame)
                renderer.scale = 0.25
                clipPreview = renderer.cgImage
                failure = nil
            } catch {
                if !Task.isCancelled { failure = localizedAppText("ride_video.failed") }
            }
        }
    }

    private func startClipExport() {
        guard let selectedClipURL else { return }
        failure = nil
        let generation = UUID()
        exportGeneration = generation
        exportTask = Task {
            do {
                let rendered = try await RideVideoExporter.renderSelectedClip(
                    sourceURL: selectedClipURL, handle: handle, rideOffsetMs: clipOffsetMs,
                    options: options,
                    points: sharedPoints,
                    isCancelled: { Task.isCancelled })
                guard generation == exportGeneration, !Task.isCancelled else {
                    try? FileManager.default.removeItem(at: rendered)
                    return
                }
                outputURL = rendered
            } catch is CancellationError {
                if generation == exportGeneration { failure = localizedAppText("ride_video.cancelled") }
            } catch {
                if generation == exportGeneration { failure = localizedAppText("ride_video.failed") }
            }
            if generation == exportGeneration { exportTask = nil }
        }
    }

    private func cancelExport() {
        exportGeneration = UUID()
        exportTask?.cancel()
        exportTask = nil
        if let outputURL { try? FileManager.default.removeItem(at: outputURL) }
        outputURL = nil
    }

    private func cancelAndClose() {
        cancelExport()
        dismiss()
    }
}
