import AVFoundation
import Observation
import WatchConnectivity
import WatchKit
import WidgetKit

@MainActor
@Observable
final class WatchLink: NSObject, WCSessionDelegate {
    private(set) var frame: WatchSnapshot?
    private(set) var reachable = false
    private(set) var errorText: String?
    private(set) var alertErrorText: String?
    private(set) var samples: [WatchSnapshot] = []
    var notice: WatchSnapshot.Notice?
    var haptics = UserDefaults.standard.object(forKey: "haptics") as? Bool ?? true {
        didSet { UserDefaults.standard.set(haptics, forKey: "haptics") }
    }
    var sound = UserDefaults.standard.bool(forKey: "sound") {
        didSet { UserDefaults.standard.set(sound, forKey: "sound") }
    }
    private var lastWrite = Date.distantPast
    private var lastReceive = Date.distantPast
    private var lastRequest = Date.distantPast
    private(set) var reconnectedUntil = Date.distantPast
    private var lastReload = UserDefaults.standard.object(forKey: "complicationLastReloadAt") as? Date ?? .distantPast
    @ObservationIgnored private var lastReloadedObservation = UserDefaults.standard.data(
        forKey: "complicationLastReloadedObservation"
    )
    .flatMap { try? JSONDecoder().decode(WatchSnapshot.self, from: $0) }
    @ObservationIgnored private var pendingSnapshot = UserDefaults.standard.data(forKey: "complicationPendingSnapshot")
        .flatMap { try? JSONDecoder().decode(WatchSnapshot.self, from: $0) }
    @ObservationIgnored private var lastObservedSnapshot = UserDefaults.standard.data(
        forKey: "complicationLastObservedSnapshot"
    )
    .flatMap { try? JSONDecoder().decode(WatchSnapshot.self, from: $0) }
    @ObservationIgnored private var observationReloadPending = UserDefaults.standard.bool(
        forKey: "complicationObservationReloadPending")
    @ObservationIgnored private var pendingReloadTask: Task<Void, Never>?
    @ObservationIgnored private var pollTask: Task<Void, Never>?
    private let complicationReloadInterval: TimeInterval = 15 * 60
    private var player: AVAudioPlayer?
    private var active = false
    private var sessionEpoch: UInt64 = 0
    private var errorEpoch: UInt64 = 0
    private var nextPollID: UInt64 = 0
    private var activePollID: UInt64?

    func start() {
        active = true
        if frame == nil, var restored = pendingSnapshot, restored.sent <= Date().addingTimeInterval(1) {
            restored.notice = nil
            frame = restored
        }
        let session = WCSession.default
        session.delegate = self
        if session.activationState == .activated {
            refresh()
        } else {
            session.activate()
        }
        startPollIfNeeded()
    }

    func suspend(clearNotice: Bool = true) {
        active = false
        sessionEpoch &+= 1
        errorEpoch &+= 1
        activePollID = nil
        pollTask?.cancel()
        pollTask = nil
        if clearNotice { notice = nil }
        if let frame {
            let now = Date()
            let target = sharedComplicationSnapshot(for: frame, at: now)
            writeSharedSnapshot(target, at: now)
        }
        pendingReloadTask?.cancel()
        pendingReloadTask = nil
    }

    private func refresh() {
        let session = WCSession.default
        reachable = session.isReachable
        if let data = session.receivedApplicationContext[WatchSnapshot.key] as? Data { receive(data) }
        // A newer application context takes priority over the deferred observation.
        servicePendingReload(at: Date())
        guard reachable, active else { return }
        lastRequest = Date()
        sendSnapshotRequest(session, sessionEpoch: sessionEpoch, errorEpoch: errorEpoch, pollID: nil)
    }

    private func startPollIfNeeded() {
        guard pollTask == nil else { return }
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                guard !Task.isCancelled, let self else { break }
                guard self.active, self.activePollID == nil else { continue }
                let session = WCSession.default
                self.reachable = session.isReachable
                let now = Date()
                if session.activationState == .activated,
                    session.isReachable,
                    now.timeIntervalSince(self.lastReceive) >= 1.2,
                    now.timeIntervalSince(self.lastRequest) >= 1.2
                {
                    self.lastRequest = now
                    self.nextPollID &+= 1
                    let pollID = self.nextPollID
                    self.activePollID = pollID
                    self.sendSnapshotRequest(
                        session,
                        sessionEpoch: self.sessionEpoch,
                        errorEpoch: self.errorEpoch,
                        pollID: pollID
                    )
                }
            }
        }
    }

    private nonisolated func sendSnapshotRequest(
        _ session: WCSession, sessionEpoch: UInt64, errorEpoch: UInt64, pollID: UInt64?
    ) {
        session.sendMessageData(
            Data(WatchSnapshot.key.utf8),
            replyHandler: { [weak self] data in
                Task { @MainActor in
                    guard let self else { return }
                    if let pollID, self.activePollID == pollID { self.activePollID = nil }
                    guard !data.isEmpty, self.active, self.sessionEpoch == sessionEpoch else { return }
                    self.receive(data)
                }
            },
            errorHandler: { [weak self] error in
                let message = error.localizedDescription
                Task { @MainActor in
                    guard let self else { return }
                    if let pollID, self.activePollID == pollID { self.activePollID = nil }
                    guard self.active, self.errorEpoch == errorEpoch else { return }
                    self.errorText = message
                }
            }
        )
    }

    private func receive(_ data: Data) {
        let now = Date()
        guard let next = WatchSnapshot.receive(data, after: frame, at: now) else { return }
        errorEpoch &+= 1
        lastReceive = now
        let previous = frame
        let wasOfflineOrStale = previous != nil && (previous?.fresh(at: now) != true || previous?.state != .live)
        frame = next
        errorText = nil
        if previous?.state != next.state || previous?.fresh(at: now) != true || previous?.unit != next.unit {
            samples.removeAll()
            if wasOfflineOrStale, next.state == .live, next.fresh(at: now) {
                reconnectedUntil = now.addingTimeInterval(2)
            }
            if notice?.saved != true { notice = nil }
        }
        if next.state == .live && next.fresh(at: now) {
            samples.append(next)
            if samples.count > 40 { samples.removeFirst() }
        }
        let sharedTarget = sharedComplicationSnapshot(for: next, at: now)
        let lifecycleChanged =
            previous?.state != next.state
            || previous?.recording != next.recording
            || previous?.operatingState != next.operatingState
        let observationChanged = sharedTarget.complicationObservationChanged(comparedTo: lastReloadedObservation)
        if lifecycleChanged || observationChanged || observationReloadPending {
            observationReloadPending = true
            pendingSnapshot = sharedTarget
            persistPendingReload()
        }
        // WidgetKit can request a timeline independently while a reload is deferred.
        // Background delivery may be the last update before suspension.
        if !active || lifecycleChanged || now.timeIntervalSince(lastWrite) >= 1 {
            writeSharedSnapshot(sharedTarget, at: now)
        }
        servicePendingReload(at: now)
        guard active, let event = next.notice, event.visible(on: next, at: now) else { return }
        notice = event
        if !event.saved { play(critical: event.critical) }
    }

    private func persistPendingReload() {
        let defaults = UserDefaults.standard
        defaults.set(observationReloadPending, forKey: "complicationObservationReloadPending")
        if let pendingSnapshot, let data = try? JSONEncoder().encode(pendingSnapshot) {
            defaults.set(data, forKey: "complicationPendingSnapshot")
        }
    }

    private func servicePendingReload(at now: Date) {
        guard active, observationReloadPending else { return }
        let remaining = WatchSnapshot.complicationReloadDelay(
            lastReload: lastReload, now: now, minimumInterval: complicationReloadInterval)
        guard remaining <= 0 else {
            schedulePendingReload(after: remaining)
            return
        }
        guard let pendingSnapshot, writeSharedSnapshot(pendingSnapshot, at: now) else { return }
        WidgetCenter.shared.reloadAllTimelines()
        lastReload = now
        lastReloadedObservation = pendingSnapshot
        observationReloadPending = false
        self.pendingSnapshot = nil
        let defaults = UserDefaults.standard
        defaults.set(now, forKey: "complicationLastReloadAt")
        if let data = try? JSONEncoder().encode(pendingSnapshot) {
            defaults.set(data, forKey: "complicationLastReloadedObservation")
        }
        defaults.set(false, forKey: "complicationObservationReloadPending")
        defaults.removeObject(forKey: "complicationPendingSnapshot")
        pendingReloadTask?.cancel()
        pendingReloadTask = nil
    }

    private func schedulePendingReload(after delay: TimeInterval) {
        guard active, observationReloadPending, pendingReloadTask == nil else { return }
        let boundedDelay = min(max(0, delay), complicationReloadInterval)
        pendingReloadTask = Task { [weak self] in
            let nanoseconds = UInt64(boundedDelay * 1_000_000_000)
            try? await Task.sleep(nanoseconds: nanoseconds)
            guard !Task.isCancelled else { return }
            self?.pendingReloadTask = nil
            self?.servicePendingReload(at: Date())
        }
    }

    private func sharedComplicationSnapshot(for next: WatchSnapshot, at now: Date) -> WatchSnapshot {
        if next.hasObservedComplicationValue, [.live, .charging].contains(next.state) {
            lastObservedSnapshot = next
            if let data = try? JSONEncoder().encode(next) {
                UserDefaults.standard.set(data, forKey: "complicationLastObservedSnapshot")
            }
            return next
        }
        if let retained = [lastObservedSnapshot, pendingSnapshot, lastReloadedObservation]
            .compactMap({ $0 })
            .first(where: { $0.hasObservedComplicationValue })
        {
            var expired = retained
            expired.expires = min(retained.expires, now)
            return expired
        }
        return next
    }

    @discardableResult
    private func writeSharedSnapshot(_ snapshot: WatchSnapshot, at date: Date) -> Bool {
        guard let store = UserDefaults(suiteName: WatchSnapshot.group) else { return false }
        var copy = snapshot
        copy.notice = nil
        guard let encoded = try? JSONEncoder().encode(copy) else { return false }
        store.set(encoded, forKey: WatchSnapshot.key)
        lastWrite = date
        return true
    }

    func play(critical: Bool) {
        alertErrorText = nil
        if haptics { WKInterfaceDevice.current().play(critical ? .failure : .notification) }
        guard sound, let url = Bundle.main.url(forResource: "Alert", withExtension: "wav") else { return }
        do {
            player = try AVAudioPlayer(contentsOf: url)
            if player?.play() != true { alertErrorText = "Couldn’t play the alert." }
        } catch {
            alertErrorText = error.localizedDescription
        }
    }

    nonisolated func session(
        _ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?
    ) {
        let message = error?.localizedDescription
        Task { @MainActor in
            if let message {
                self.errorText = message
                self.servicePendingReload(at: Date())
            } else {
                self.refresh()
            }
        }
    }

    nonisolated func sessionReachabilityDidChange(_ session: WCSession) {
        Task { @MainActor in self.refresh() }
    }

    nonisolated func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
        guard let data = context[WatchSnapshot.key] as? Data else { return }
        Task { @MainActor in self.receive(data) }
    }

    nonisolated func session(_ session: WCSession, didReceiveMessageData data: Data) {
        Task { @MainActor in self.receive(data) }
    }
}
