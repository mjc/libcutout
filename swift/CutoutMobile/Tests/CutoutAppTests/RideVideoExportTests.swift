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
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(
            assetWriterInput: input,
            sourcePixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                kCVPixelBufferWidthKey as String: 16,
                kCVPixelBufferHeightKey as String: 16,
                kCVPixelBufferCGImageCompatibilityKey as String: true,
                kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
            ])
        writer.add(input)
        XCTAssertTrue(writer.startWriting())
        writer.startSession(atSourceTime: .zero)
        for tick: Int64 in [0, 2, 9] {
            while !input.isReadyForMoreMediaData { await Task.yield() }
            var buffer: CVPixelBuffer?
            XCTAssertEqual(
                CVPixelBufferPoolCreatePixelBuffer(
                    kCFAllocatorDefault, try XCTUnwrap(adaptor.pixelBufferPool), &buffer), kCVReturnSuccess)
            XCTAssertTrue(
                adaptor.append(try XCTUnwrap(buffer), withPresentationTime: CMTime(value: tick, timescale: 10)))
        }
        input.markAsFinished()
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            writer.finishWriting { continuation.resume() }
        }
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
        let resultURL = try await RideVideoExporter.renderSelectedClip(
            sourceURL: sourceURL, handle: handle, rideOffsetMs: 0,
            options: RideVideoExportOptions(), points: [], isCancelled: { false })
        defer { try? FileManager.default.removeItem(at: resultURL) }

        let asset = AVURLAsset(url: resultURL)
        let tracks = try await asset.load(.tracks)
        XCTAssertEqual(tracks.map(\.mediaType), [.video])
        let metadata = try await asset.load(.commonMetadata)
        XCTAssertTrue(metadata.isEmpty)
        let videoTrack = try XCTUnwrap(tracks.first)
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
        reader.add(output)
        XCTAssertTrue(reader.startReading())
        var times: [Double] = []
        while let sample = output.copyNextSampleBuffer() {
            times.append(CMSampleBufferGetPresentationTimeStamp(sample).seconds)
        }
        XCTAssertEqual(times.count, 3)
        XCTAssertEqual(times[1], 0.2, accuracy: 0.03)
        XCTAssertEqual(times[2], 0.9, accuracy: 0.03)
    }
}
