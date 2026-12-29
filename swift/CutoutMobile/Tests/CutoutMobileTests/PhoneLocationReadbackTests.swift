import CoreLocation
import CutoutMobileFFI
import XCTest

@testable import CutoutMobile

final class PhoneLocationReadbackTests: XCTestCase {
    @MainActor
    func testRideLocationManagerKeepsAcquiringAcrossStops() async {
        let inspected = expectation(description: "Policy inspected on manager run loop")
        let adapter = CutoutSessionPhoneLocationAdapter(
            clock: MonotonicClock(), wallClock: Date.init,
            onSnapshot: { _, _ in }, onLocationUpdate: { _ in }, onAvailabilityChange: {}
        )
        adapter.inspectManagerForTesting { manager in
            XCTAssertFalse(Thread.isMainThread)
            XCTAssertFalse(manager.pausesLocationUpdatesAutomatically)
            XCTAssertEqual(manager.desiredAccuracy, kCLLocationAccuracyBestForNavigation)
            XCTAssertEqual(manager.activityType, .fitness)
            inspected.fulfill()
        }
        await fulfillment(of: [inspected], timeout: 10)
    }

    func testGpsFreshnessDetailsResolveFromThePackageCatalog() {
        XCTAssertEqual(pevLocalizedText("gps.detail.unavailable"), "GPS unavailable")
        XCTAssertEqual(pevLocalizedText("gps.detail.fresh"), "fresh GPS")
        XCTAssertEqual(pevLocalizedText("gps.detail.stale"), "stale GPS")
    }

    func testTelemetryFreshnessUsesOneSharedTwoSecondThreshold() {
        XCTAssertEqual(RideTelemetryFreshnessPolicy.staleAfter, MonotonicMilliseconds(2_000))
    }

    func testRustGpsSpeedUsesInjectedMonotonicFreshnessBoundaries() {
        let readback = PhoneLocationReadback(
            snapshot: snapshot(sampleTime: 10_000, speed: 2_500),
            receivedAt: MonotonicMilliseconds(10_000)
        )

        XCTAssertEqual(readback.speed.millimetersPerSecond, 2_500)
        XCTAssertEqual(readback.speedUnit, RideUnits.speedUnit)
        XCTAssertEqual(readback.freshness(at: MonotonicMilliseconds(11_999)), .fresh)
        XCTAssertEqual(readback.freshness(at: MonotonicMilliseconds(12_000)), .fresh)
        XCTAssertEqual(readback.freshness(at: MonotonicMilliseconds(12_001)), .stale)
        XCTAssertEqual(readback.detail(at: MonotonicMilliseconds(12_001)), "stale GPS")
    }

    func testGpsFreshnessUsesTheSharedRideUpdateAgeType() {
        let readback = PhoneLocationReadback(
            snapshot: snapshot(sampleTime: 10_000, speed: 2_500),
            receivedAt: MonotonicMilliseconds(10_000)
        )

        let age = rideUpdateAge(
            updatedAt: MonotonicMilliseconds(10_000),
            at: MonotonicMilliseconds(12_001),
            staleAfter: RideTelemetryFreshnessPolicy.staleAfter
        )

        XCTAssertEqual(readback.freshness(at: MonotonicMilliseconds(12_001)), age.freshness)
    }

    func testMissingRustGpsSpeedIsExplicitlyUnavailable() {
        let readback = PhoneLocationReadback(snapshot: snapshot(sampleTime: 10_000, speed: nil))

        XCTAssertEqual(readback.freshness(at: MonotonicMilliseconds(10_001)), .unavailable)
        XCTAssertEqual(readback.speed.displayValue, "--")
        XCTAssertEqual(readback.speedUnit, "")
        XCTAssertEqual(readback.detail(at: MonotonicMilliseconds(10_001)), "GPS unavailable")
    }

    func testCoreLocationSamplePreservesAccuracyMetricsAtTheBoundary() {
        let sample = MobilePhoneLocationSampleDto(
            wallClockUnixMs: 1_700_000_000_000,
            sourceTimestampUnixSeconds: nil,
            latitudeDegrees: 39.7,
            longitudeDegrees: -104.9,
            altitudeMeters: 1_600,
            horizontalAccuracyMeters: 4,
            verticalAccuracyMeters: 6,
            speedMetersPerSecond: 2,
            speedAccuracyMetersPerSecond: 0.2,
            courseDegrees: 90,
            courseAccuracyDegrees: 3
        )
        let state = MobilePhoneLocationState()

        _ = state.ingest(sample: sample)
        let readback = state.currentSnapshot().latestSample

        XCTAssertEqual(readback?.horizontalAccuracyMeters, 4)
        XCTAssertEqual(readback?.verticalAccuracyMeters, 6)
        XCTAssertEqual(readback?.speedAccuracyMetersPerSecond, 0.2)
        XCTAssertEqual(readback?.courseAccuracyDegrees, 3)
    }

    private func snapshot(sampleTime: UInt64, speed: Int32?) -> MobilePhoneLocationSnapshotDto {
        let sample = MobilePhoneLocationSampleDto(
            wallClockUnixMs: sampleTime,
            sourceTimestampUnixSeconds: nil,
            latitudeDegrees: 39.7,
            longitudeDegrees: -104.9,
            altitudeMeters: 1_600,
            horizontalAccuracyMeters: 4,
            verticalAccuracyMeters: 6,
            speedMetersPerSecond: speed.map { Double($0) / 1_000 },
            speedAccuracyMetersPerSecond: 0.2,
            courseDegrees: 90,
            courseAccuracyDegrees: 3
        )
        let reading = speed.map {
            SpeedReading(
                value: Speed(value: $0),
                source: .reported,
                quality: .known,
                verification: .unverified
            )
        }
        return MobilePhoneLocationSnapshotDto(latestSample: sample, gpsSpeed: reading)
    }
}
