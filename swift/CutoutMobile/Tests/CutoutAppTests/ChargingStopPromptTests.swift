import CutoutMobileFFI
import XCTest

@testable import CutoutApp

@MainActor
final class ChargingStopPromptTests: XCTestCase {
    private let suggestion = MobileChargingStopPromptDto(
        rideId: "00000000-0000-0000-0000-000000000001",
        coordinate: MobileMapCoordinateDto(latitudeDegrees: 40, longitudeDegrees: -105)
    )

    func testAcceptanceOpensTheExistingUnsavedEditorAtTheDetectedLocation() {
        let presentation = RideMapPresentationState()
        XCTAssertTrue(presentation.beginChargingStop(suggestion, locale: Locale(identifier: "en_US")))
        XCTAssertEqual(presentation.mode, .charging)
        XCTAssertEqual(presentation.chargingEditor?.stage, .details)
        XCTAssertEqual(presentation.chargingEditor?.coordinate, suggestion.coordinate)
        XCTAssertEqual(presentation.chargingEditor?.accessNote, "")
        XCTAssertFalse(presentation.chargingEditor?.canSave ?? true)
    }

    func testAcceptanceDoesNotReplaceAnExistingDraft() {
        let presentation = RideMapPresentationState()
        let existing = ChargingSpotEditorModel(coordinate: suggestion.coordinate)
        existing.accessNote = "Keep these entrance instructions"
        presentation.chargingEditor = existing
        XCTAssertFalse(presentation.beginChargingStop(suggestion, locale: .current))
        XCTAssertTrue(presentation.chargingEditor === existing)
        XCTAssertEqual(existing.accessNote, "Keep these entrance instructions")
    }

    func testHistoryIsPersistedOnlyAfterVisiblePromptAcknowledgesOnce() async throws {
        var dismissals = 0
        let suggestion = suggestion
        let model = ChargingStopPromptModel(
            query: { _, _ in .offer(prompt: suggestion) },
            acknowledge: { _ in true },
            dismiss: { dismissals += 1 }
        )
        await model.refresh(location: nil)
        await model.refresh(location: nil)
        XCTAssertEqual(model.prompt, suggestion)
        XCTAssertEqual(dismissals, 0, "A candidate must not be acknowledged before native presentation")

        let generation = try XCTUnwrap(model.promptGeneration)
        let firstReceipt = await model.didPresent(suggestion, generation: generation)
        let duplicateReceipt = await model.didPresent(suggestion, generation: generation)
        XCTAssertTrue(firstReceipt)
        XCTAssertFalse(duplicateReceipt)
        model.dismiss()
        XCTAssertNil(model.prompt)
        XCTAssertEqual(dismissals, 1)
    }

    func testHiddenCandidateIsNotPublishedOrAcknowledged() async {
        let suggestion = suggestion
        var queriedAvailability: [Bool] = []
        var acknowledgements = 0
        let model = ChargingStopPromptModel(
            query: { _, canPresent in
                queriedAvailability.append(canPresent)
                return .offer(prompt: suggestion)
            },
            acknowledge: { _ in
                acknowledgements += 1
                return true
            },
            dismiss: {}
        )

        await model.refresh(location: nil, canPresent: false)

        XCTAssertNil(model.prompt)
        XCTAssertEqual(queriedAvailability, [false])
        XCTAssertEqual(acknowledgements, 0)
    }

    func testFailedNativePresentationRetiresCandidateWithoutPersistingHistory() async throws {
        let suggestion = suggestion
        var acknowledgements = 0
        var dismissals = 0
        let model = ChargingStopPromptModel(
            query: { _, _ in .offer(prompt: suggestion) },
            acknowledge: { _ in
                acknowledgements += 1
                return true
            },
            dismiss: { dismissals += 1 }
        )

        await model.refresh(location: nil)
        let generation = try XCTUnwrap(model.promptGeneration)
        let receipt = await model.didPresent(suggestion, generation: generation, canPresent: false)
        XCTAssertFalse(receipt)

        XCTAssertNil(model.prompt)
        XCTAssertNil(model.promptGeneration)
        XCTAssertEqual(acknowledgements, 0)
        XCTAssertEqual(dismissals, 1)
    }

    func testLateAppearanceReceiptForRetiredCandidateCannotAcknowledge() async throws {
        let suggestion = suggestion
        var acknowledgements = 0
        let model = ChargingStopPromptModel(
            query: { _, _ in .offer(prompt: suggestion) },
            acknowledge: { _ in
                acknowledgements += 1
                return true
            },
            dismiss: {}
        )

        await model.refresh(location: nil)
        let retiredGeneration = try XCTUnwrap(model.promptGeneration)
        await model.refresh(location: nil, canPresent: false)
        await model.didPresent(suggestion, generation: retiredGeneration)

        XCTAssertNil(model.prompt)
        XCTAssertEqual(acknowledgements, 0)
    }

    func testLateAppearanceReceiptCannotAcknowledgeAReplacementWithTheSameCandidate() async throws {
        let suggestion = suggestion
        var acknowledgements = 0
        let model = ChargingStopPromptModel(
            query: { _, canPresent in canPresent ? .offer(prompt: suggestion) : .noAssociatedRide },
            acknowledge: { _ in
                acknowledgements += 1
                return true
            },
            dismiss: {}
        )

        await model.refresh(location: nil)
        let retiredGeneration = try XCTUnwrap(model.promptGeneration)
        let retiredReceipt = await model.didPresent(suggestion, generation: retiredGeneration, canPresent: false)
        XCTAssertFalse(retiredReceipt)
        await model.refresh(location: nil)
        let currentGeneration = try XCTUnwrap(model.promptGeneration)

        XCTAssertNotEqual(currentGeneration, retiredGeneration)
        let oldReceipt = await model.didPresent(suggestion, generation: retiredGeneration, canPresent: false)
        XCTAssertFalse(oldReceipt)
        XCTAssertEqual(model.prompt, suggestion, "A stale failure receipt must not retire the replacement")
        let currentReceipt = await model.didPresent(suggestion, generation: currentGeneration)
        XCTAssertTrue(currentReceipt)
        XCTAssertEqual(acknowledgements, 1)
    }

    func testLatePersistenceReceiptCannotAcknowledgeOrRetireReplacementPrompt() async throws {
        let suggestion = suggestion
        let entered = expectation(description: "persistence acknowledgement entered")
        var continuation: CheckedContinuation<Bool, Never>?
        var shouldSuspend = true
        let model = ChargingStopPromptModel(
            query: { _, _ in .offer(prompt: suggestion) },
            acknowledge: { _ in
                guard shouldSuspend else { return true }
                return await withCheckedContinuation {
                    continuation = $0
                    entered.fulfill()
                }
            },
            dismiss: {}
        )

        await model.refresh(location: nil)
        let firstGeneration = try XCTUnwrap(model.promptGeneration)
        let receipt = Task { await model.didPresent(suggestion, generation: firstGeneration) }
        await fulfillment(of: [entered], timeout: 2)
        model.dismiss()
        await model.refresh(location: nil)
        let replacementGeneration = try XCTUnwrap(model.promptGeneration)
        XCTAssertNotEqual(firstGeneration, replacementGeneration)

        shouldSuspend = false
        continuation?.resume(returning: true)
        let staleReceipt = await receipt.value
        XCTAssertFalse(staleReceipt)
        XCTAssertEqual(model.promptGeneration, replacementGeneration)
        XCTAssertEqual(model.prompt, suggestion)
        let replacementReceipt = await model.didPresent(suggestion, generation: replacementGeneration)
        XCTAssertTrue(replacementReceipt)
    }

    func testCancelledReadCannotConsumeAnUnseenLocation() async {
        await assertLateReadIsIgnored(cancel: true)
    }

    func testDismissedReadCannotResurrectThePromptWithoutTaskCancellation() async {
        await assertLateReadIsIgnored(cancel: false)
    }

    private func assertLateReadIsIgnored(cancel: Bool) async {
        let entered = expectation(description: "Rust read entered")
        var continuation: CheckedContinuation<MobileChargingStopDecisionDto, Never>?
        var acknowledgements = 0
        let model = ChargingStopPromptModel(
            query: { _, _ in
                await withCheckedContinuation {
                    continuation = $0
                    entered.fulfill()
                }
            },
            acknowledge: { _ in
                acknowledgements += 1
                return true
            },
            dismiss: {}
        )
        let read = Task { await model.refresh(location: nil) }
        await fulfillment(of: [entered], timeout: 2)
        model.dismiss()
        if cancel { read.cancel() }
        continuation?.resume(returning: .offer(prompt: suggestion))
        await read.value
        XCTAssertNil(model.prompt)
        XCTAssertEqual(acknowledgements, 0)
    }

    func testEndedRideWithdrawsThePendingPrompt() async {
        let source = DecisionSource(.offer(prompt: suggestion))
        let model = ChargingStopPromptModel(
            query: { _, _ in source.decision }, acknowledge: { _ in true }, dismiss: {}
        )
        await model.refresh(location: nil)
        XCTAssertNotNil(model.prompt)
        source.decision = .rideEnded
        await model.refresh(location: nil)
        XCTAssertNil(model.prompt)
    }
}

@MainActor
private final class DecisionSource {
    var decision: MobileChargingStopDecisionDto

    init(_ decision: MobileChargingStopDecisionDto) {
        self.decision = decision
    }
}
