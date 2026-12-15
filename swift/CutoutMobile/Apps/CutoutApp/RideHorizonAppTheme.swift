import CutoutMobile
import SwiftUI

extension DevicePickerRow {
    var glyphColor: Color {
        switch glyphKind {
        case .scooter: RideHorizonTheme.coral
        case .hoverboard: RideHorizonTheme.mutedInk
        case .electricUnicycle, .onewheel, .systemSymbol: RideHorizonTheme.amber
        }
    }

    var glyphBackground: Color { glyphColor.opacity(isSupported ? 0.12 : 0.16) }
    var titleColor: Color { canConnect ? RideHorizonTheme.ink : RideHorizonTheme.mutedInk }
    var secondaryTextColor: Color { RideHorizonTheme.mutedInk }
}

enum RideStatusTone: Equatable {
    case warning
    case eucRide
    case vescRide
}

struct RideKeyValueRow: Identifiable {
    let id: String
    let label: String
    let metricValue: PevDashboardMetricValue
    var value: String { metricValue.displayText }
    var accessibilityValueText: String { metricValue.accessibilityText }

    init(id: String, label: String, metricValue: PevDashboardMetricValue) {
        self.id = id
        self.label = label
        self.metricValue = metricValue
    }
}
