import AVFoundation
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
}
