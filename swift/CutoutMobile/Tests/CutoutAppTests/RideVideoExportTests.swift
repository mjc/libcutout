import AVFoundation
import CoreVideo
import CutoutMobileFFI
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

@MainActor
final class RideVideoExportTests: XCTestCase {
    func testDurableRoutePrivacyRadiusValidatesPersistsAndDoesNotOverwrite() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("ShareRoutePrivacy-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let path = directory.appendingPathComponent("rides.sqlite").path
        defer { try? FileManager.default.removeItem(at: directory) }

        let database = try openRideDatabase(path: path)
        XCTAssertEqual(try database.shareRoutePrivacyRadiusM(), 200)
        for radius in [UInt32(100), 200, 500, 1_000] {
            XCTAssertEqual(try database.saveShareRoutePrivacyRadiusM(radiusM: radius), radius)
            XCTAssertEqual(try database.shareRoutePrivacyRadiusM(), radius)
        }
        XCTAssertThrowsError(try database.saveShareRoutePrivacyRadiusM(radiusM: 201))
        XCTAssertEqual(try database.importLegacyShareRoutePrivacyRadiusM(radiusM: 100), 1_000)
        try database.shutdown()

        let reopened = try openRideDatabase(path: path)
        defer { try? reopened.shutdown() }
        XCTAssertEqual(try reopened.shareRoutePrivacyRadiusM(), 1_000)
    }

    func testRouteSharingRejectsCroppedMapsAndHonorsRadiusChanges() {
        let points = (0..<4).map { index in
            MobileRideMapRouteDisplayPoint(
                sequence: UInt64(index), segmentId: 1, latitudeDegrees: 0,
                longitudeDegrees: Double(index) * 0.003, privacyClass: .precise,
                connectedToPrevious: index > 0)
        }
        func metadata(_ count: UInt64) -> MobileRideMapRouteEndpointMetadata {
            .init(
                canonicalStartSequence: 0, canonicalEndSequence: 3, canonicalStartVisible: true,
                canonicalEndVisible: true, sourcePointCount: 4, candidatePointCount: count)
        }
        XCTAssertTrue(ShareRoutePrivacySettings.coversRide(points, endpointMetadata: metadata(4)))
        XCTAssertFalse(ShareRoutePrivacySettings.coversRide(points, endpointMetadata: metadata(3)))
        XCTAssertFalse(ShareRoutePrivacySettings.coversRide(Array(points.dropFirst()), endpointMetadata: metadata(4)))
        XCTAssertFalse(mobileShareRouteRadiusIsSupported(radiusM: 201))
        XCTAssertEqual(ShareRoutePrivacySettings.validRadius(201), ShareRoutePrivacySettings.defaultRadius)
        let trimmed = ShareRoutePrivacySettings.project(points, radiusM: 200)
        XCTAssertNotNil(trimmed.geoJson)
        XCTAssertEqual(trimmed.points.map(\.longitudeDegrees), [0.003, 0.006])
        XCTAssertNil(ShareRoutePrivacySettings.project(points, radiusM: 500).geoJson)
    }

    func testSharePrivacyOmitsRouteCrossingSavedZone() {
        let points = [-0.02, -0.01, 0.01, 0.02].map {
            MobileShareRoutePointDto(
                latitudeDegrees: 0,
                longitudeDegrees: $0,
                connectedToPrevious: true
            )
        }
        let result = mobileSharedRideRoute(
            points: points,
            radiusM: 200,
            zones: [
                MobileShareRouteZoneDto(
                    latitudeDegrees: 0,
                    longitudeDegrees: 0,
                    radiusM: 500
                )
            ]
        )
        XCTAssertTrue(result.points.isEmpty)
        XCTAssertNil(result.geoJson)
    }

    func testVideoCursorAppearsOnlyAtAnExactRetainedRoutePoint() {
        let cursor = MobileRideDetailCursorDto(
            cursorElapsedMs: 0,
            inGap: false,
            sampleIndex: 0,
            matchedElapsedMs: 0,
            latitudeE7: 400_000_000,
            longitudeE7: -1_050_000_000,
            speedMmPerS: nil,
            headroomPermille: nil,
            batteryPercent: nil,
            segmentId: 0,
            activeListeningEventIndex: nil
        )
        let retained = MobileShareRoutePointDto(
            latitudeDegrees: 40,
            longitudeDegrees: -105,
            connectedToPrevious: false
        )
        let retainedIndex = MobileShareRouteCursorIndex(points: [retained])
        XCTAssertTrue(ShareRoutePrivacySettings.cursorIsRetained(cursor, by: retainedIndex))
        let privatePoint = MobileShareRoutePointDto(
            latitudeDegrees: 40.001,
            longitudeDegrees: -105,
            connectedToPrevious: false
        )
        let privateIndex = MobileShareRouteCursorIndex(points: [privatePoint])
        XCTAssertFalse(ShareRoutePrivacySettings.cursorIsRetained(cursor, by: privateIndex))
    }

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
        // A short local PCM alert provides a real audio track without using a music provider.
        let soundURL = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Apps/CutoutWatch/Alert.wav")
        let sound = AVURLAsset(url: soundURL)
        let audioTracks = try await sound.loadTracks(withMediaType: .audio)
        let audioTrack = try XCTUnwrap(audioTracks.first)
        let formats = try await audioTrack.load(.formatDescriptions)
        let soundReader = try AVAssetReader(asset: sound)
        let audioOutput = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
        let samples = soundReader.outputProvider(for: audioOutput)
        let audioInput = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: formats.first)
        let audioReceiver = writer.inputReceiver(for: audioInput)
        let receiver = writer.inputPixelBufferReceiver(for: input, pixelBufferAttributes: attributes)
        try writer.start()
        writer.startSession(atSourceTime: .zero)
        try soundReader.start()
        while let sample = try await samples.next() {
            try await audioReceiver.append(sample)
        }
        audioReceiver.finish()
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
                elapsedMs: 0, latitudeE7: 400_000_000, longitudeE7: -1_050_000_000, speedMmPerS: 4_000,
                headroomPermille: 700,
                batteryPercent: 80, segmentId: 0),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000, latitudeE7: 400_000_000, longitudeE7: -1_050_000_000, speedMmPerS: 6_000,
                headroomPermille: 500,
                batteryPercent: 70, segmentId: 0),
        ])
        let handle = MobileRideDetailTimelineHandle(timeline: timeline, listeningEvents: [])
        let original = try Data(contentsOf: sourceURL)
        let sourceAsset = AVURLAsset(url: sourceURL)
        let originalAudio = try await sourceAsset.loadTracks(withMediaType: .audio)
        XCTAssertEqual(originalAudio.count, 1)
        let sourceMetadata = try await sourceAsset.load(.metadata)
        XCTAssertTrue(sourceMetadata.contains { $0.identifier == .quickTimeMetadataLocationISO6709 })
        let resultURL = try await RideVideoExporter.renderSelectedClip(
            sourceURL: sourceURL, handle: handle, rideOffsetMs: 0,
            options: RideVideoExportOptions(), points: [], isCancelled: { false })
        defer { try? FileManager.default.removeItem(at: resultURL) }

        let asset = AVURLAsset(url: resultURL)
        let tracks = try await asset.load(.tracks)
        XCTAssertEqual(tracks.count, 1)
        XCTAssertEqual(tracks.first?.mediaType, AVMediaType.video)
        XCTAssertEqual(try Data(contentsOf: sourceURL), original)
        let metadata = try await asset.load(.metadata)
        XCTAssertFalse(metadata.contains { $0.identifier == .quickTimeMetadataLocationISO6709 })
        XCTAssertFalse(metadata.contains { $0.commonKey == .commonKeyLocation })
        let videoTrack = try XCTUnwrap(tracks.first)
        let reader = try AVAssetReader(asset: asset)
        // Compressed samples include decode-order dependencies and edit markers. Check displayed images.
        let output = AVAssetReaderTrackOutput(
            track: videoTrack,
            outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
        let provider = reader.outputProvider(for: output)
        try reader.start()
        var times: [Double] = []
        while let sample = try await provider.next() {
            XCTAssertTrue(sample.withUnsafeSampleBuffer { CMSampleBufferGetImageBuffer($0) != nil })
            times.append(sample.presentationTimeStamp.seconds)
        }
        guard times.count == 3 else { return XCTFail("Expected three presentation times, got \(times)") }
        XCTAssertEqual(times[0], 0, accuracy: 0.03)
        XCTAssertEqual(times[1], 0.2, accuracy: 0.03)
        XCTAssertEqual(times[2], 0.9, accuracy: 0.03)
    }

    func testRustRouteCursorIndexRejectsGapsAndUnretainedBoundaryCoordinates() {
        let index = MobileShareRouteCursorIndex(points: [
            MobileShareRoutePointDto(
                latitudeDegrees: 40.000_000_04,
                longitudeDegrees: -105.000_000_04,
                connectedToPrevious: false
            )
        ])
        XCTAssertTrue(index.containsCursor(latitudeE7: 400_000_000, longitudeE7: -1_050_000_000, inGap: false))
        XCTAssertFalse(index.containsCursor(latitudeE7: 400_000_001, longitudeE7: -1_050_000_000, inGap: false))
        XCTAssertFalse(index.containsCursor(latitudeE7: 400_000_000, longitudeE7: -1_050_000_000, inGap: true))
    }

}
