import CutoutMobileFFI
import XCTest

@testable import CutoutMobile

@MainActor
final class MusicProviderTransportExecutorTests: XCTestCase {
    func testOverlappingAppleCommandsAdmitOnlyOneRustTransport() async {
        let lifecycle = MobileMusicProviderLifecycle()
        let provider = try! XCTUnwrap(lifecycle.beginProviderSession())
        let gate = TestAsyncGate<Bool>()
        let transport = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )

        let first = Task { @MainActor in
            await transport.perform(
                owner: .provider(providerGeneration: provider),
                command: .play
            ) { _, completion in
                Task { @MainActor in completion(await gate.wait()) }
            }
        }
        let started = await gate.waitUntilOperationStarted()
        XCTAssertTrue(started)

        let overlapping = await transport.perform(
            owner: .provider(providerGeneration: provider),
            command: .play
        ) { _, completion in completion(true) }
        XCTAssertEqual(overlapping, .refused)

        await gate.resume(returning: true)
        let firstOutcome = await first.value
        XCTAssertEqual(firstOutcome, .accepted)
    }

    func testProviderChangeRejectsLateAppleCommandCompletion() async {
        let lifecycle = MobileMusicProviderLifecycle()
        let apple = try! XCTUnwrap(lifecycle.beginProviderSession())
        let gate = TestAsyncGate<Bool>()
        let transport = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )
        let command = Task { @MainActor in
            await transport.perform(
                owner: .provider(providerGeneration: apple),
                command: .play
            ) { _, completion in
                Task { @MainActor in completion(await gate.wait()) }
            }
        }
        let started = await gate.waitUntilOperationStarted()
        XCTAssertTrue(started)

        transport.apply(lifecycle.retireProviderSession(id: apple))
        _ = lifecycle.beginProviderSession()
        await gate.resume(returning: true)

        let outcome = await command.value
        XCTAssertEqual(outcome, .unavailable)
    }

    func testAppleBackgroundSuspensionCompletesPendingCommand() async {
        let lifecycle = MobileMusicProviderLifecycle()
        let provider = try! XCTUnwrap(lifecycle.beginProviderSession())
        let gate = TestAsyncGate<Bool>()
        let transport = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )
        let command = Task { @MainActor in
            await transport.perform(
                owner: .provider(providerGeneration: provider),
                command: .play
            ) { _, completion in
                Task { @MainActor in completion(await gate.wait()) }
            }
        }
        let started = await gate.waitUntilOperationStarted()
        XCTAssertTrue(started)

        transport.apply(lifecycle.suspend())

        let outcome = await command.value
        XCTAssertEqual(outcome, .unavailable)
        await gate.resume(returning: true)
    }

    func testAlreadyCancelledCommandDoesNotDispatchProviderEffect() async {
        let lifecycle = MobileMusicProviderLifecycle()
        let provider = try! XCTUnwrap(lifecycle.beginProviderSession())
        let transport = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )
        var dispatched = false
        let command = Task { @MainActor in
            await transport.perform(
                owner: .provider(providerGeneration: provider),
                command: .play
            ) { _, completion in
                dispatched = true
                completion(true)
            }
        }
        command.cancel()

        let outcome = await command.value
        XCTAssertEqual(outcome, .unavailable)
        XCTAssertFalse(dispatched)
    }
}
