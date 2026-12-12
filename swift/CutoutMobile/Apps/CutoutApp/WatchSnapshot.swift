import Foundation

/// Only presentation values cross the paired link. No device identifiers, route or commands.
struct WatchSnapshot: Codable, Equatable, Sendable {
    static let key = "ride.v1"
    static let group = "group.lol.cutout.app.watch"
    enum State: String, Codable {
        case idle, connecting, disconnected, live, charging, delayed
    }

    struct Notice: Codable, Equatable {
        var created = Date()
        var title: String
        var body: String
        var critical: Bool
        var saved = false

        func visible(on frame: WatchSnapshot, at date: Date) -> Bool {
            if saved { return date.timeIntervalSince(created) < 30 }
            return frame.state == .live && frame.fresh(at: date)
                && date.timeIntervalSince(created) < 5
        }
    }

    var sent: Date
    var expires: Date
    var state: State
    var speed: Double?
    var unit = ""
    var battery: Int?
    var voltage: String?
    var current: String?
    var power: String?
    var watts: Double?
    var motor: String?
    var controller: String?
    var margin: Double?
    var marginName = "PWM"
    var minimum: String?
    var duty: String?
    var duration: String?
    var recording = false
    var distance: String?
    var average: String?
    var peak: String?
    var alarmLimit: Int?
    var alarmsEnabled = false
    var authorized = false
    var notice: Notice?

    func fresh(at date: Date) -> Bool {
        date >= sent.addingTimeInterval(-1) && date < expires
    }

    /// Only the phone's current ride can populate the speed face preview.
    func speedFace(at date: Date) -> Self {
        guard state == .live, fresh(at: date) else {
            return Self(sent: sent, expires: expires, state: .idle)
        }
        return self
    }

    var hasObservedComplicationValue: Bool {
        speed != nil || battery != nil || margin != nil || voltage != nil || current != nil || watts != nil
            || duration != nil
    }

    static func complicationReloadDelay(lastReload: Date, now: Date, minimumInterval: TimeInterval) -> TimeInterval {
        max(0, minimumInterval - now.timeIntervalSince(lastReload))
    }

    func complicationObservationChanged(comparedTo previous: Self?) -> Bool {
        guard let previous else { return true }
        return previous.speed != speed
            || previous.battery != battery
            || previous.margin != margin
            || previous.duration != duration
            || previous.distance != distance
    }

    static func receive(_ data: Data, after previous: Self?, at date: Date) -> Self? {
        guard let next = try? JSONDecoder().decode(Self.self, from: data),
            next.sent <= date.addingTimeInterval(1),
            previous.map({ next.sent > $0.sent || $0.sent > date.addingTimeInterval(1) }) ?? true
        else { return nil }
        return next
    }
}
