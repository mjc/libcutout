import AVFoundation
import CoreVideo
import CutoutMobileFFI
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

@MainActor
final class RideVideoExportTests: XCTestCase {
    func testLocationRequiresOptInAndCannotReplaceAllTelemetry() {
        var options = RideVideoExportOptions()
        XCTAssertFalse(options.route)
        XCTAssertTrue(options.hasTelemetry)
        options.route = true
        options.speed = false
        options.headroom = false
        options.battery = false
        XCTAssertFalse(options.hasTelemetry)
    }

    func testCreatesSilentVideoOnlyClipFromRideTimeline() async throws {
        let timeline = mobileBuildRideDetailTimeline(samples: [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0,
                latitudeE7: 400_000_000,
                longitudeE7: -1_050_000_000,
                speedMmPerS: 4_000,
                headroomPermille: 700,
                batteryPercent: 80,
                segmentId: 0
            ),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000,
                latitudeE7: 400_010_000,
                longitudeE7: -1_050_010_000,
                speedMmPerS: 6_000,
                headroomPermille: 500,
                batteryPercent: 70,
                segmentId: 0
            ),
        ])
        let handle = MobileRideDetailTimelineHandle(timeline: timeline, listeningEvents: [])
        let url = try await RideVideoExporter.render(
            handle: handle,
            options: RideVideoExportOptions(),
            points: [],
            isCancelled: { false }
        )
        defer { try? FileManager.default.removeItem(at: url) }

        let asset = AVURLAsset(url: url)
        let tracks = try await asset.load(.tracks)
        let videoTracks = tracks.filter { $0.mediaType == .video }
        XCTAssertEqual(videoTracks.count, 1)
        XCTAssertTrue(tracks.allSatisfy { $0.mediaType == .video })
        let track = try XCTUnwrap(videoTracks.first)
        let size = try await track.load(.naturalSize)
        XCTAssertEqual(size, CGSize(width: 720, height: 1280))
        let duration = try await asset.load(.duration)
        XCTAssertEqual(duration.seconds, 2, accuracy: 0.1)
    }

    func testSelectedClipDerivativePreservesVariableFrameTimestampsAndDropsAudio() async throws {
        let sourceURL = FileManager.default.temporaryDirectory.appendingPathComponent(
            "selected-\(UUID().uuidString).mov")
        defer { try? FileManager.default.removeItem(at: sourceURL) }
        let writer = try AVAssetWriter(outputURL: sourceURL, fileType: .mov)
        let input = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: [
                AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 16, AVVideoHeightKey: 16,
            ])
        let location = AVMutableMetadataItem()
        location.identifier = .quickTimeMetadataLocationISO6709
        location.value = "+40.000-105.000/" as NSString
        location.dataType = kCMMetadataBaseDataType_UTF8 as String
        writer.metadata = [location]
        let attributes = CVPixelBufferCreationAttributes(
            pixelFormatType: CVPixelFormatType(rawValue: kCVPixelFormatType_32BGRA),
            size: CVImageSize(width: 16, height: 16), compatibility: [.cgImage, .cgBitmapContext])
        let receiver = writer.inputPixelBufferReceiver(for: input, pixelBufferAttributes: attributes)
        try writer.start()
        writer.startSession(atSourceTime: .zero)
        let pool = try XCTUnwrap(receiver.pixelBufferPool)
        for tick: Int64 in [0, 2, 9] {
            var buffer = try pool.makeMutablePixelBuffer()
            try buffer.accessUnsafeMutableRawPlaneBytes { planes in
                for plane in planes { plane.bytes.initializeMemory(as: UInt8.self, repeating: 0) }
            }
            try await receiver.append(CVReadOnlyPixelBuffer(buffer), with: CMTime(value: tick, timescale: 10))
        }
        receiver.finish()
        await writer.finishWriting()
        XCTAssertEqual(writer.status, .completed, "\(String(describing: writer.error))")

        let timeline = mobileBuildRideDetailTimeline(samples: [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0, latitudeE7: nil, longitudeE7: nil, speedMmPerS: 4_000, headroomPermille: 700,
                batteryPercent: 80, segmentId: 0),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000, latitudeE7: nil, longitudeE7: nil, speedMmPerS: 6_000, headroomPermille: 500,
                batteryPercent: 70, segmentId: 0),
        ])
        let handle = MobileRideDetailTimelineHandle(timeline: timeline, listeningEvents: [])
        let original = try Data(contentsOf: sourceURL)
        let sourceMetadata = try await AVURLAsset(url: sourceURL).load(.metadata)
        XCTAssertTrue(sourceMetadata.contains { $0.identifier == .quickTimeMetadataLocationISO6709 })
        let resultURL = try await RideVideoExporter.renderSelectedClip(
            sourceURL: sourceURL, handle: handle, rideOffsetMs: 0,
            options: RideVideoExportOptions(), points: [], isCancelled: { false })
        defer { try? FileManager.default.removeItem(at: resultURL) }

        let asset = AVURLAsset(url: resultURL)
        let tracks = try await asset.load(.tracks)
        XCTAssertEqual(tracks.map(\.mediaType), [.video])
        XCTAssertEqual(try Data(contentsOf: sourceURL), original)
        let metadata = try await asset.load(.metadata)
        XCTAssertFalse(
            metadata.contains {
                $0.identifier == .quickTimeMetadataLocationISO6709 || $0.commonKey == .commonKeyLocation
            })
        let videoTrack = try XCTUnwrap(tracks.first)
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
        reader.add(output)
        try reader.start()
        var times: [Double] = []
        while let sample = output.copyNextSampleBuffer() {
            times.append(CMSampleBufferGetPresentationTimeStamp(sample).seconds)
        }
        guard times.count == 3 else { return XCTFail("Expected three presentation times, got \(times)") }
        times.sort()
        XCTAssertEqual(times[0], 0, accuracy: 0.03)
        XCTAssertEqual(times[1], 0.2, accuracy: 0.03)
        XCTAssertEqual(times[2], 0.9, accuracy: 0.03)
    }
}
