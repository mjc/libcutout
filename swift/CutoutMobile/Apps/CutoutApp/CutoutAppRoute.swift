import CutoutMobile

enum EucPackScreen: Hashable {
    case root
    case bmsOverview
    case bmsCellMap
    case bmsCellDetail(Int?)
    case bmsUnknownTopology
    case bmsNoData

    init?(screenID: PevScreenID) {
        switch screenID {
        case .bmsOverview: self = .bmsOverview
        case .bmsCellMap: self = .bmsCellMap
        case .bmsCellDetail: self = .bmsCellDetail(nil)
        case .bmsUnknownTopology: self = .bmsUnknownTopology
        case .bmsNoData: self = .bmsNoData
        case .eucRide, .vescRide, .vescDebug: return nil
        }
    }

    var screenID: PevScreenID? {
        switch self {
        case .root: nil
        case .bmsOverview: .bmsOverview
        case .bmsCellMap: .bmsCellMap
        case .bmsCellDetail: .bmsCellDetail
        case .bmsUnknownTopology: .bmsUnknownTopology
        case .bmsNoData: .bmsNoData
        }
    }

    func hasAvailableSelectedGroup(in groupIndices: [Int]?) -> Bool {
        guard case .bmsCellDetail(let selectedGroupIndex?) = self,
            let groupIndices
        else {
            return true
        }
        return groupIndices.contains(selectedGroupIndex)
    }
}

enum CutoutAppRoute: Hashable {
    case devicePicker
    case nearbyScan
    case more
    case eucRide
    case lighting(LightingRideContext)
    case eucPack(EucPackScreen)
    case tune
    case vescRide
    case vescDebug
    case capture
    case camera
    case rideMap
    case rideMapDetail(rideID: String)
    case garage
    case garageVehicle(platformIdentifier: String)
    case watches
    case music
    case captures
    case permissions
    case phoneSettings
    case rideDisplay
    case account
    case help

    static func initialRoute() -> CutoutAppRoute {
        .devicePicker
    }

    static func route(for screenID: PevScreenID) -> CutoutAppRoute {
        switch screenID {
        case .eucRide:
            .eucRide
        case .vescRide:
            .vescRide
        case .bmsOverview, .bmsCellMap, .bmsCellDetail, .bmsUnknownTopology, .bmsNoData:
            .eucPack(EucPackScreen(screenID: screenID)!)
        case .vescDebug:
            .vescDebug
        }
    }

    static func route(for connectionRoute: DevicePickerConnectionRoute?) -> CutoutAppRoute {
        switch connectionRoute {
        case .electricUnicycle?:
            .eucRide
        case .onewheel?, .eskate?, .scooter?:
            .vescRide
        case nil:
            .devicePicker
        }
    }

    static func rideShell(for connectionRoute: DevicePickerConnectionRoute?) -> CutoutAppRoute {
        switch connectionRoute {
        case .electricUnicycle?:
            .eucRide
        case .onewheel?, .eskate?, .scooter?, nil:
            .vescRide
        }
    }

    static func route(forNavigationTarget navigationTarget: PevNavigationTarget) -> CutoutAppRoute {
        route(forNavigationTarget: navigationTarget, from: nil)
    }

    static func route(
        forNavigationTarget navigationTarget: PevNavigationTarget,
        from source: CutoutAppRoute?
    ) -> CutoutAppRoute {
        switch navigationTarget {
        case .devicePicker:
            .devicePicker
        case .more:
            .more
        case .camera:
            .camera
        case .screen(let screenID):
            route(for: screenID)
        case .eucPack:
            .eucPack(.root)
        case .tune:
            .tune
        case .vescRide:
            .vescRide
        case .rideMap:
            .rideMap
        case .lighting:
            .lighting(source?.lightingContext ?? .euc)
        }
    }

    static func navigationPath(for route: CutoutAppRoute) -> [CutoutAppRoute] {
        switch route {
        case .devicePicker:
            []
        case .nearbyScan:
            [.nearbyScan]
        case .rideMapDetail(let rideID):
            [.rideMap, .rideMapDetail(rideID: rideID)]
        case .eucPack, .vescDebug, .rideDisplay:
            [.tune, route]
        case .garageVehicle(let platformIdentifier):
            [.more, .garage, .garageVehicle(platformIdentifier: platformIdentifier)]
        case .camera, .lighting, .garage, .watches, .music, .captures, .permissions, .phoneSettings, .account, .help:
            [.more, route]
        case .more, .eucRide, .tune, .vescRide, .capture, .rideMap:
            [route]
        }
    }

    /// Projects the visible navigation from the current path and connection facts.
    /// Keeping this deterministic lets SwiftUI recover from a delayed or reset path write.
    static func projectedNavigationPath(
        from path: [Self],
        connectionState: ConnectionState,
        isRecordOnlyCapture: Bool
    ) -> [Self] {
        let route = path.last ?? .devicePicker
        switch connectionState.navigationIntent(isRecordOnlyCapture: isRecordOnlyCapture) {
        case .openCapture:
            return route == .devicePicker || route == .nearbyScan ? navigationPath(for: .capture) : path
        case .openRide(let connectionRoute):
            let shell = rideShell(for: connectionRoute)
            let nearbyFromGarage = route == .nearbyScan && path.dropLast().last == .garage
            if route == .devicePicker || (route == .nearbyScan && !nearbyFromGarage)
                || ((route == .eucRide || route == .vescRide) && route != shell)
            {
                return navigationPath(for: shell)
            }
            return path
        case .returnToPicker:
            return route.preservesNavigationOnConnectionLoss ? path : navigationPath(for: .devicePicker)
        case .stay:
            return path
        }
    }

    static func ridePreview(in path: [Self]) -> Self? {
        guard path.dropLast().last == .rideDisplay else { return nil }
        switch path.last {
        case .eucRide, .vescRide: return path.last
        default: return nil
        }
    }

    /// The first primary section selects a tab; only its children belong to the stack.
    static func navigationRoot(for navigationPath: [Self]) -> Self {
        switch navigationPath.first {
        case .eucRide?, .vescRide?, .tune?, .rideMap?, .more?:
            navigationPath[0]
        case .devicePicker?, .nearbyScan?, .capture?, .lighting?, .eucPack?, .vescDebug?, .camera?, .rideMapDetail?,
            .garage?, .garageVehicle?, .watches?, .music?, .captures?, .permissions?, .phoneSettings?, .rideDisplay?,
            .account?, .help?, nil:
            .devicePicker
        }
    }

    static func stackNavigationPath(for navigationPath: [Self], root: Self? = nil) -> [Self] {
        if let root, navigationRoot(for: navigationPath) != root { return [] }
        return navigationRoot(for: navigationPath) == .devicePicker
            ? navigationPath
            : Array(navigationPath.dropFirst())
    }

    static func replacingStackNavigationPath(_ stackPath: [Self], in navigationPath: [Self], root: Self? = nil)
        -> [Self]
    {
        if let root, navigationRoot(for: navigationPath) != root { return navigationPath }
        return Self.navigationPath(for: navigationRoot(for: navigationPath)) + stackPath
    }

    var preservesNavigationOnConnectionLoss: Bool {
        switch self {
        case .nearbyScan, .capture, .camera, .rideMap, .rideMapDetail, .lighting, .more,
            .garage, .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings, .account, .help:
            true
        case .devicePicker, .eucRide, .eucPack, .tune, .rideDisplay, .vescRide, .vescDebug:
            false
        }
    }

    private func routeTabs(
        for connectionRoute: DevicePickerConnectionRoute?,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> [PevScreenTab] {
        let board = opensBoardRideShell(route: connectionRoute, protocolFamily: protocolFamily)
        switch self {
        case .devicePicker, .nearbyScan, .capture, .camera, .rideMap, .rideMapDetail, .more,
            .garage, .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings, .account, .help:
            return []
        case .eucRide:
            return PevRideTabs.eucRideTabs(selected: .eucRide)
        case .lighting(let context):
            switch context {
            case .euc:
                return PevRideTabs.eucRideTabs(lightingSelected: true)
            case .vesc:
                return PevRideTabs.vescRideTabs(lightingSelected: true)
            }
        case .eucPack:
            return PevRideTabs.eucRideTabs(isTuneSelected: true)
        case .tune, .rideDisplay:
            if board {
                return PevRideTabs.vescRideTabs(isTuneSelected: true)
            }
            return PevRideTabs.eucRideTabs(isTuneSelected: true)
        case .vescRide:
            return PevRideTabs.vescRideTabs(selected: .vescRide)
        case .vescDebug:
            return PevRideTabs.vescRideTabs(isTuneSelected: true)
        }
    }

    func navigationTabs(
        for connectionRoute: DevicePickerConnectionRoute?,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> [PevScreenTab] {
        let cameraTab = PevScreenTab(
            id: .camera, title: localizedAppText("navigation.section.camera"),
            isSelected: self == .camera, destinationTarget: .camera
        )
        let board = opensBoardRideShell(route: connectionRoute, protocolFamily: protocolFamily)
        if self == .devicePicker || self == .nearbyScan
            || (!board && connectionRoute == nil
                && (self == .camera || self == .more || self == .rideMap || isRideMapDetail || isMoreDestination))
        {
            return [
                PevScreenTab(
                    id: .devices, title: localizedAppText("navigation.tab.devices"),
                    isSelected: self == .devicePicker || self == .nearbyScan, destinationTarget: .devicePicker
                ),
                PevScreenTab(
                    id: .map, title: pevLocalizedText("tab.map"),
                    isSelected: self == .rideMap || isRideMapDetail, destinationTarget: .rideMap
                ),
                cameraTab,
                PevScreenTab(
                    id: .lighting, title: localizedAppText("navigation.section.lighting"),
                    isSelected: self == .lighting(.euc) || self == .lighting(.vesc), destinationTarget: .lighting
                ),
            ]
        }
        let tabs: [PevScreenTab]
        switch self {
        case .camera, .rideMap, .rideMapDetail, .more,
            .garage, .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings, .account, .help:
            guard connectionRoute != nil || board else {
                return [
                    PevScreenTab(
                        id: .map,
                        title: pevLocalizedText("tab.map"),
                        isSelected: true,
                        destinationTarget: .rideMap
                    )
                ]
            }
            let connectedTabs = board ? PevRideTabs.vescRideTabs() : PevRideTabs.eucRideTabs()
            tabs = connectedTabs.map { tab in
                PevScreenTab(
                    id: tab.id,
                    title: tab.title,
                    isSelected: (self == .rideMap || isRideMapDetail) && tab.id == .map,
                    destinationScreenID: tab.destinationScreenID,
                    destinationTarget: tab.destinationTarget,
                    disabledReason: tab.disabledReason
                )
            }
        case .devicePicker, .nearbyScan, .capture, .eucRide, .lighting, .eucPack, .tune, .rideDisplay, .vescRide,
            .vescDebug:
            tabs = routeTabs(for: connectionRoute, protocolFamily: protocolFamily)
        }
        guard !tabs.isEmpty else { return tabs }
        var result = tabs
        result.insert(
            cameraTab,
            at: result.firstIndex(where: { $0.id == .map }) ?? result.endIndex
        )
        return result
    }

    func availableNavigationTabs(
        for connectionRoute: DevicePickerConnectionRoute?,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> [PevScreenTab] {
        navigationTabs(for: connectionRoute, protocolFamily: protocolFamily).filter {
            $0.isEnabled && $0.destinationTarget != nil
        }
    }

    func primaryNavigationTabs(
        for connectionRoute: DevicePickerConnectionRoute?,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> [PevScreenTab] {
        let destinations = availableNavigationTabs(for: connectionRoute, protocolFamily: protocolFamily)
        let primary = destinations.filter { $0.id == .ride || $0.id == .map || $0.id == .tune || $0.id == .devices }
        let secondary = moreNavigationTabs(for: connectionRoute, protocolFamily: protocolFamily)
        guard !secondary.isEmpty else { return primary }
        return primary + [
            PevScreenTab(
                id: .more, title: localizedAppText("navigation.section.more"),
                isSelected: self == .more || isMoreDestination || secondary.contains(where: \.isSelected),
                destinationTarget: .more
            )
        ]
    }

    func moreNavigationTabs(
        for connectionRoute: DevicePickerConnectionRoute?,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> [PevScreenTab] {
        availableNavigationTabs(for: connectionRoute, protocolFamily: protocolFamily).filter {
            $0.id != .ride && $0.id != .map && $0.id != .tune && $0.id != .devices
                && $0.id != .pack && $0.id != .debug
        }
    }

    var isMoreDestination: Bool {
        switch self {
        case .camera, .lighting, .garage, .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings,
            .account, .help:
            true
        case .devicePicker, .nearbyScan, .more, .eucRide, .eucPack, .tune, .rideDisplay, .vescRide, .vescDebug,
            .capture, .rideMap,
            .rideMapDetail:
            false
        }
    }

    private var isRideMapDetail: Bool {
        if case .rideMapDetail = self { return true }
        return false
    }

    func destination(
        for tab: PevScreenTab,
        connectionRoute: DevicePickerConnectionRoute? = nil,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> CutoutAppRoute? {
        guard let target = tab.destinationTarget else { return nil }
        if tab.id == .more, isMoreDestination { return self }
        if tab.id == .tune {
            if case .eucPack = self { return self }
            if self == .vescDebug { return self }
        }
        if tab.id == .pack, case .eucPack = self { return self }
        return destination(
            forNavigationTarget: target, connectionRoute: connectionRoute, protocolFamily: protocolFamily)
    }

    func destination(
        forNavigationTarget target: PevNavigationTarget,
        connectionRoute: DevicePickerConnectionRoute? = nil,
        protocolFamily: DeviceDetectionProtocolFamily? = nil
    ) -> CutoutAppRoute {
        let connectedSource =
            opensBoardRideShell(route: connectionRoute, protocolFamily: protocolFamily)
            ? CutoutAppRoute.vescRide
            : Self.route(for: connectionRoute)
        let source = lightingContext == nil ? connectedSource : self
        return Self.route(forNavigationTarget: target, from: source)
    }

    private var lightingContext: LightingRideContext? {
        switch self {
        case .eucRide, .eucPack, .lighting(.euc): .euc
        case .vescRide, .vescDebug, .lighting(.vesc): .vesc
        case .devicePicker, .nearbyScan, .more, .tune, .rideDisplay, .capture, .camera, .rideMap, .rideMapDetail,
            .garage,
            .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings, .account, .help:
            nil
        }
    }

    var selectedBmsGroupIndex: Int? {
        guard case .eucPack(.bmsCellDetail(let groupIndex)) = self else { return nil }
        return groupIndex
    }

}

enum LightingRideContext: Hashable {
    case euc
    case vesc
}
