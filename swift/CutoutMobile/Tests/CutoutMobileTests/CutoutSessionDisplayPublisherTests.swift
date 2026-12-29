import Foundation
import Synchronization
import XCTest

@testable import CutoutMobile

private final class NativePublisherReference: @unchecked Sendable {
    let publisher: CutoutSessionDisplayPublisher
    init(_ publisher: CutoutSessionDisplayPublisher) { self.publisher = publisher }
}

private final class ManualDisplayTimer: CutoutDisplayTimerScheduling, @unchecked Sendable {
    private struct State {
        var now: ContinuousClock.Instant = .now
        var handler: (@Sendable () -> Void)?
        var scheduledDelay: Duration?
        var invalidated = false
    }

    private let state = Mutex(State())

    var now: ContinuousClock.Instant { state.withLock { $0.now } }
    var scheduledDelay: Duration? { state.withLock { $0.scheduledDelay } }

    func setEventHandler(_ handler: @escaping @Sendable () -> Void) {
        state.withLock { $0.handler = handler }
    }

    func schedule(after duration: Duration) {
        state.withLock {
            guard !$0.invalidated else { return }
            $0.scheduledDelay = duration
        }
    }

    func cancelScheduling() {
        state.withLock { $0.scheduledDelay = nil }
    }

    func invalidate() {
        state.withLock {
            $0.invalidated = true
            $0.scheduledDelay = nil
            $0.handler = nil
        }
    }

    func advance(by duration: Duration) {
        state.withLock { $0.now = $0.now.advanced(by: duration) }
    }

    @MainActor
    func captureQueuedEvent() -> (@Sendable () -> Void)? {
        state.withLock { $0.scheduledDelay != nil ? $0.handler : nil }
    }

    @MainActor
    func fireIfScheduled() {
        let handler: (@Sendable () -> Void)? = state.withLock {
            guard !$0.invalidated, $0.scheduledDelay != nil else { return nil }
            $0.scheduledDelay = nil
            return $0.handler
        }
        handler?()
    }
}

private final class NativePublicationRecorder: Sendable {
    private let values = Mutex<[UInt64]>([])
    private let onPublish: (@Sendable (UInt64) -> Void)?
    var counts: [UInt64] { values.withLock { $0 } }

    init(onPublish: (@Sendable (UInt64) -> Void)? = nil) {
        self.onPublish = onPublish
    }

    // Construct callbacks outside MainActor so the old implementation can expose
    // its wrong-thread behavior as an assertion instead of terminating XCTest.
    func makePublisher() -> CutoutSessionDisplayPublisher {
        CutoutSessionDisplayPublisher(
            clock: MonotonicClock(), intervalMilliseconds: 10,
            onDisplayStateChange: { [self] value in
                values.withLock { $0.append(value.notificationCount) }
                onPublish?(value.notificationCount)
            },
            onRecord: { _ in }
        )
    }
}

final class CutoutSessionDisplayPublisherTests: XCTestCase {
    private func finishNativeBurst(_ completion: DispatchSemaphore) { completion.wait() }

    @MainActor
    private func drainMainQueue() async {
        let drained = expectation(description: "main queue drained")
        DispatchQueue.main.async { drained.fulfill() }
        await fulfillment(of: [drained], timeout: 5)
    }

    @MainActor
    func testPreviouslyQueuedTimerCannotConsumeAReplacementBeforeItsCurrentDeadline() {
        let clock = Mutex(MonotonicMilliseconds(1_000))
        let values = Mutex<[UInt64]>([])
        let timer = ManualDisplayTimer()
        let publisher = CutoutSessionDisplayPublisher(
            clock: MonotonicClock(now: { clock.withLock { $0 } }), intervalMilliseconds: 100,
            timer: timer,
            onDisplayStateChange: { value in values.withLock { $0.append(value.notificationCount) } },
            onRecord: { _ in }
        )
        publisher.submit(RideDisplayState(notificationCount: 1), queuedAt: MonotonicMilliseconds(1_000))
        XCTAssertEqual(values.withLock { $0 }, [1])

        clock.withLock { $0 = MonotonicMilliseconds(1_050) }
        publisher.submit(RideDisplayState(notificationCount: 2), queuedAt: MonotonicMilliseconds(1_050))
        XCTAssertEqual(timer.scheduledDelay, .milliseconds(50))
        // Simulate a timer event already queued before the replacement payload reschedules it.
        let staleQueuedEvent = timer.captureQueuedEvent()

        timer.advance(by: .milliseconds(75))
        clock.withLock { $0 = MonotonicMilliseconds(1_100) }
        publisher.submit(RideDisplayState(notificationCount: 3), queuedAt: MonotonicMilliseconds(1_100))
        XCTAssertEqual(values.withLock { $0 }, [1, 3])

        clock.withLock { $0 = MonotonicMilliseconds(1_101) }
        publisher.submit(RideDisplayState(notificationCount: 4), queuedAt: MonotonicMilliseconds(1_101))
        XCTAssertEqual(timer.scheduledDelay, .milliseconds(99))

        timer.advance(by: .milliseconds(30))
        staleQueuedEvent?()
        XCTAssertEqual(values.withLock { $0 }, [1, 3])
        XCTAssertEqual(timer.scheduledDelay, .milliseconds(69))

        timer.advance(by: .milliseconds(69))
        timer.fireIfScheduled()
        XCTAssertEqual(values.withLock { $0 }, [1, 3, 4])
        publisher.cancel()
    }

    @MainActor
    func testInactivePresentationRetainsLatestWithoutPublishingAndCatchesUpOnActivation() {
        let values = Mutex<[RideDisplayState]>([])
        let timer = ManualDisplayTimer()
        let publisher = CutoutSessionDisplayPublisher(
            clock: MonotonicClock(), intervalMilliseconds: 10,
            timer: timer,
            onDisplayStateChange: { value in values.withLock { $0.append(value) } },
            onRecord: { _ in }
        )
        publisher.setActive(false)
        for index in 1...100 {
            let latest = RideDisplayState(notificationCount: UInt64(index))
            publisher.submit(latest, queuedAt: MonotonicClock().now())
        }
        XCTAssertNil(timer.scheduledDelay)
        timer.fireIfScheduled()
        XCTAssertTrue(values.withLock { $0.isEmpty })
        publisher.setActive(true)
        XCTAssertEqual(values.withLock { $0.map(\.notificationCount) }, [100])
        publisher.cancel()
    }

    @MainActor
    func testBurstFromNativeQueueQueuesOnlyLatestPublicationAndCancelDropsPendingState() async {
        let published = expectation(description: "latest burst publication delivered")
        published.assertForOverFulfill = false
        let recorder = NativePublicationRecorder(onPublish: { count in
            if count == 2_000 { published.fulfill() }
        })
        let publisher = recorder.makePublisher()
        // The main actor is occupied during this native queue burst.
        let reference = NativePublisherReference(publisher)
        let completed = DispatchSemaphore(value: 0)
        DispatchQueue(label: "test.native-presentation").async {
            for index in 1...2_000 {
                let value = RideDisplayState(notificationCount: UInt64(index))
                reference.publisher.submit(value, queuedAt: MonotonicClock().now())
            }
            completed.signal()
        }
        finishNativeBurst(completed)
        await fulfillment(of: [published], timeout: 5)
        await drainMainQueue()
        XCTAssertEqual(recorder.counts, [2_000])
        publisher.setActive(false)
        let pending = RideDisplayState(notificationCount: 2_001)
        publisher.submit(pending, queuedAt: MonotonicClock().now())
        publisher.cancel()
        publisher.setActive(true)
        await drainMainQueue()
        XCTAssertEqual(recorder.counts, [2_000])
    }
}
