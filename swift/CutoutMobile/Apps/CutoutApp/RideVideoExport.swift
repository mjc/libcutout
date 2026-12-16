import AVFoundation
import CoreVideo
import CutoutMobile
import CutoutMobileFFI
import SwiftUI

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
    let points: [MobileRideMapRouteDisplayPoint]

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            RideHorizonTheme.canvas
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
                path, with: .color(.cyan), style: StrokeStyle(lineWidth: 5, lineCap: .round, lineJoin: .round))
            if let cursor, !cursor.inGap, let latitudeE7 = cursor.latitudeE7, let longitudeE7 = cursor.longitudeE7 {
                let marker = CGPoint(
                    x: originX + (Double(longitudeE7) / 10_000_000 - minX) * scale,
                    y: size.height - originY - (Double(latitudeE7) / 10_000_000 - minY) * scale)
                let rect = CGRect(x: marker.x - 9, y: marker.y - 9, width: 18, height: 18)
                context.fill(Path(ellipseIn: rect), with: .color(.white))
                context.stroke(Path(ellipseIn: rect), with: .color(.cyan), lineWidth: 4)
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
        points: [MobileRideMapRouteDisplayPoint],
        isCancelled: @escaping @MainActor () -> Bool
    ) async throws -> URL {
        let count = Int(handle.videoFrameCount())
        guard count > 0, options.hasTelemetry else { throw ExportError.noFrames }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("ride-\(UUID().uuidString).mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let settings: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 720, AVVideoHeightKey: 1280,
        ]
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        input.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(
            assetWriterInput: input,
            sourcePixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                kCVPixelBufferWidthKey as String: 720, kCVPixelBufferHeightKey as String: 1280,
                kCVPixelBufferCGImageCompatibilityKey as String: true,
                kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
            ])
        guard writer.canAdd(input) else {
            try? FileManager.default.removeItem(at: url)
            throw ExportError.writerUnavailable
        }
        writer.add(input)
        guard writer.startWriting() else {
            try? FileManager.default.removeItem(at: url)
            throw writer.error ?? ExportError.writerUnavailable
        }
        writer.startSession(atSourceTime: .zero)
        do {
            for index in 0..<count {
                try Task.checkCancellation()
                guard !isCancelled() else { throw CancellationError() }
                while !input.isReadyForMoreMediaData {
                    guard writer.status == .writing else { throw writer.error ?? ExportError.writerUnavailable }
                    try await Task.sleep(for: .milliseconds(12))
                    try Task.checkCancellation()
                }
                let time = handle.videoFrameTimeUs(frameIndex: UInt32(index))
                let cursor = time.flatMap { handle.videoFrame(presentationUs: $0, rideOffsetMs: 0) }
                let view = RideVideoExportFrame(cursor: cursor, options: options, points: options.route ? points : [])
                let renderer = ImageRenderer(content: view)
                renderer.scale = 1
                guard let image = renderer.cgImage, let buffer = makePixelBuffer(image, adaptor: adaptor) else {
                    throw ExportError.frameRender
                }
                let pts = CMTime(value: Int64(index), timescale: 15)
                guard adaptor.append(buffer, withPresentationTime: pts) else {
                    throw writer.error ?? ExportError.appendFrame
                }
                await Task.yield()
            }
            input.markAsFinished()
            await writer.finishWriting()
            try Task.checkCancellation()
            guard !isCancelled() else { throw CancellationError() }
            guard writer.status == .completed else { throw writer.error ?? ExportError.finish }
            return url
        } catch {
            writer.cancelWriting()
            try? FileManager.default.removeItem(at: url)
            throw error
        }
    }

    private static func makePixelBuffer(_ image: CGImage, adaptor: AVAssetWriterInputPixelBufferAdaptor)
        -> CVPixelBuffer?
    {
        guard let pool = adaptor.pixelBufferPool else { return nil }
        var buffer: CVPixelBuffer?
        guard CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, pool, &buffer) == kCVReturnSuccess, let buffer
        else { return nil }
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        guard
            let context = CGContext(
                data: CVPixelBufferGetBaseAddress(buffer), width: 720, height: 1280,
                bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        context.draw(image, in: CGRect(x: 0, y: 0, width: 720, height: 1280))
        return buffer
    }

    enum ExportError: Error { case noFrames, writerUnavailable, frameRender, appendFrame, finish }
}

@MainActor
struct RideVideoExportSheet: View {
    @Environment(\.dismiss) private var dismiss
    let handle: MobileRideDetailTimelineHandle
    let routePoints: [MobileRideMapRouteDisplayPoint]
    @State private var options = RideVideoExportOptions()
    @State private var exportTask: Task<Void, Never>?
    @State private var outputURL: URL?
    @State private var failure: String?
    @State private var exportGeneration = UUID()

    private var frameCount: Int { Int(handle.videoFrameCount()) }
    private var durationText: String { RideUnits.durationText(milliseconds: UInt64(frameCount * 1000 / 15)) }

    var body: some View {
        NavigationStack {
            Form {
                Section(localizedAppText("ride_video.length")) {
                    LabeledContent(localizedAppText("ride_video.recap"), value: durationText)
                    Text(localizedAppText("ride_video.format"))
                        .font(.footnote).foregroundStyle(.secondary)
                }
                Section(localizedAppText("ride_video.gauges")) {
                    Toggle(localizedAppText("ride_video.speed"), isOn: $options.speed)
                    Toggle(localizedAppText("ride_video.headroom"), isOn: $options.headroom)
                    Toggle(localizedAppText("ride_video.battery"), isOn: $options.battery)
                    Toggle(localizedAppText("ride_video.route"), isOn: $options.route)
                    if options.route {
                        Text(localizedAppText("ride_video.location_notice"))
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Section {
                    Text(localizedAppText("ride_video.privacy"))
                        .font(.footnote).foregroundStyle(.secondary)
                    if let failure { Text(failure).foregroundStyle(.red) }
                    if let outputURL {
                        ShareLink(item: outputURL) {
                            Label(localizedAppText("ride_video.share"), systemImage: "square.and.arrow.up")
                        }
                    } else {
                        Button {
                            startExport()
                        } label: {
                            if exportTask == nil {
                                Label(localizedAppText("ride_video.create"), systemImage: "video")
                            } else {
                                HStack {
                                    ProgressView()
                                    Text(localizedAppText("common.cancel"))
                                }
                            }
                        }
                        .disabled(frameCount == 0 || !options.hasTelemetry)
                        .accessibilityIdentifier("ride-video.create")
                    }
                }
            }
            .navigationTitle(localizedAppText("ride_video.title"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(localizedAppText("common.cancel")) { cancelAndClose() }
                }
            }
        }
        .onDisappear { cancelExport() }
        .onChange(of: options) { _, _ in
            cancelExport()
            failure = nil
        }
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
                    points: routePoints,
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
