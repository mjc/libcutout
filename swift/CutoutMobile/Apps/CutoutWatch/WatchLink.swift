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
    private(set) var samples: [WatchSnapshot] = []
    var notice: WatchSnapshot.Notice?
    var haptics = UserDefaults.standard.object(forKey: "haptics") as? Bool ?? true {
        didSet { UserDefaults.standard.set(haptics, forKey: "haptics") }
    }
    var sound = UserDefaults.standard.bool(forKey: "sound") {
        didSet { UserDefaults.standard.set(sound, forKey: "sound") }
    }
    private var lastWrite = Date.distantPast
    private(set) var reconnectedUntil = Date.distantPast
    private var lastReload = UserDefaults.standard.object(forKey: "complicationLastReloadAt") as? Date ?? .distantPast
    private var lastReloadedObservation: WatchSnapshot?
    private var observationReloadPending = false
    private let complicationReloadInterval: TimeInterval = 15 * 60
    private var player: AVAudioPlayer?
    private var active = false

    func start() {
        active = true
        let session = WCSession.default
        session.delegate = self
        if session.activationState == .activated {
            refresh()
        } else {
            session.activate()
        }
    }

    func suspend() {
        active = false
        notice = nil
    }

    private func refresh() {
        let session = WCSession.default
        reachable = session.isReachable
        if let data = session.receivedApplicationContext[WatchSnapshot.key] as? Data { receive(data) }
        guard reachable, active else { return }
        session.sendMessageData(Data(WatchSnapshot.key.utf8), replyHandler: nil) { [weak self] error in
            let message = error.localizedDescription
            Task { @MainActor in self?.errorText = message }
        }
    }

    private func receive(_ data: Data) {
        let now = Date()
        guard let next = WatchSnapshot.receive(data, after: frame, at: now) else { return }
        let previous = frame
        frame = next
        errorText = nil
        if previous?.state != next.state || previous?.fresh(at: now) != true {
            samples.removeAll()
            if previous != nil, next.state == .live, next.fresh(at: now) {
                reconnectedUntil = now.addingTimeInterval(2)
            }
            if notice?.saved != true { notice = nil }
        }
        if next.state == .live && next.fresh(at: now) {
            samples.append(next)
            if samples.count > 40 { samples.removeFirst() }
        }
        let lifecycleChanged =
            previous?.state != next.state
            || previous?.recording != next.recording
        let observationChanged =
            lastReloadedObservation.map { old in
                old.speed != next.speed
                    || old.battery != next.battery
                    || old.margin != next.margin
                    || old.duration != next.duration
                    || old.distance != next.distance
            } ?? true
        observationReloadPending = observationReloadPending || observationChanged
        let reload =
            lifecycleChanged
            || (observationReloadPending && now.timeIntervalSince(lastReload) >= complicationReloadInterval)
        if reload || now.timeIntervalSince(lastWrite) >= 1 {
            var copy = next
            copy.notice = nil
            if let store = UserDefaults(suiteName: WatchSnapshot.group),
                let encoded = try? JSONEncoder().encode(copy)
            {
                store.set(encoded, forKey: WatchSnapshot.key)
                lastWrite = now
                if reload {
                    WidgetCenter.shared.reloadAllTimelines()
                    lastReload = now
                    lastReloadedObservation = next
                    observationReloadPending = false
                    UserDefaults.standard.set(now, forKey: "complicationLastReloadAt")
                }
            }
        }
        guard active, let event = next.notice, event.visible(on: next, at: now) else { return }
        notice = event
        if !event.saved { play(critical: event.critical) }
    }

    func play(critical: Bool) {
        errorText = nil
        if haptics { WKInterfaceDevice.current().play(critical ? .failure : .notification) }
        guard sound, let url = Bundle.main.url(forResource: "Alert", withExtension: "wav") else { return }
        do {
            player = try AVAudioPlayer(contentsOf: url)
            if player?.play() != true { errorText = "Couldn’t play the alert." }
        } catch {
            errorText = error.localizedDescription
        }
    }

    nonisolated func session(
        _ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?
    ) {
        let message = error?.localizedDescription
        Task { @MainActor in
            if let message { self.errorText = message } else { self.refresh() }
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
