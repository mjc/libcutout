import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import MapKit
import SwiftUI

struct ChargingMapContentView: View {
    private enum DisplayMode: Hashable {
        case map
        case list
    }

    private struct DetailItem: Identifiable {
        let id: String
        let fallback: MobileChargingSpotDto

        init(_ spot: MobileChargingSpotDto) {
            id = spot.id
            fallback = spot
        }
    }

    private enum SheetRoute: Identifiable {
        case details(DetailItem)
        case issues
        case editor(ChargingSpotEditorModel)

        var id: String {
            switch self {
            case .details(let item): "details-\(item.id)"
            case .issues: "issues"
            case .editor(let model): "editor-\(ObjectIdentifier(model))"
            }
        }
    }

    private struct CountryLookupID: Hashable {
        let editor: ObjectIdentifier
        let hasLocation: Bool
    }

    @Bindable private var model: ChargingMapModel
    @Binding private var editor: ChargingSpotEditorModel?
    @Binding private var mapPosition: MapCameraPosition
    @Binding private var isEditorSuspended: Bool
    @Binding private var nearbyScrollPosition: ScrollPosition
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.locale) private var locale
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.rideCockpitPaletteTokens) private var paletteTokens
    private let cameraDidChange: (MapCameraUpdateContext) -> Void
    private let defaultCameraSpan: MKCoordinateSpan
    private let phoneLocationSample: MobilePhoneLocationSampleDto?
    private let liveRideSnapshot: MobileRideMapSnapshotDto?
    private let onReturnToLive: () -> Void
    private let currentEditorSpotID: String?
    private let onEditorSpotIDChange: (String?) -> Void
    @State private var locationSamples = ChargingLocationSampleSelector()
    @State private var mapCameraSnapshot = ChargingMapCameraSnapshot()
    @State private var pendingMapSelection = false
    @State private var visibleCenter: CLLocationCoordinate2D?
    @State private var cameraSpan: MKCoordinateSpan?
    @State private var userMovedCamera = false
    @State private var displayMode = DisplayMode.map
    @State private var sheetRoute: SheetRoute?
    @State private var editorLaunchError: MobileChargingError?
    @State private var knownVoltages: Set<UInt16> = [120, 230, 240]
    @State private var cameraRevision = 0
    @State private var selectedPopupHeight: CGFloat = 154
    @State private var listScrollPosition = ScrollPosition(idType: String.self)

    @ScaledMetric(relativeTo: .body) private var pinHeight: CGFloat = 46
    private let pinTailHeight: CGFloat = 7
    static let thumbControlSize: CGFloat = 56
    static let drawerCornerRadius: CGFloat = 24

    struct ActiveRideBannerState: Equatable {
        let isPaused: Bool
        let elapsedText: String
        let distanceText: String
        let elapsedSpokenValue: String
    }

    static func activeRideBannerState(for snapshot: MobileRideMapSnapshotDto?) -> ActiveRideBannerState? {
        guard let snapshot, snapshot.state.isOpen else { return nil }
        return ActiveRideBannerState(
            isPaused: snapshot.state == .paused,
            elapsedText: RideMapMetricFormatting.elapsedTimeText(for: snapshot.summary),
            distanceText: RideMapMetricFormatting.distanceText(for: snapshot.summary),
            elapsedSpokenValue: RideMapMetricFormatting.elapsedTimeSpokenValue(for: snapshot.summary)
        )
    }

    private var palette: RideCockpitPaletteTokens {
        paletteTokens
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    init(
        model: ChargingMapModel, editor: Binding<ChargingSpotEditorModel?>,
        mapPosition: Binding<MapCameraPosition>,
        cameraDidChange: @escaping (MapCameraUpdateContext) -> Void = { _ in },
        defaultCameraSpan: MKCoordinateSpan = RideMapPresentationState.sharedLocalSpan,
        phoneLocationSample: MobilePhoneLocationSampleDto? = nil,
        liveRideSnapshot: MobileRideMapSnapshotDto? = nil,
        onReturnToLive: @escaping () -> Void = {},
        isEditorSuspended: Binding<Bool> = .constant(false),
        currentEditorSpotID: String? = nil,
        onEditorSpotIDChange: @escaping (String?) -> Void = { _ in },
        nearbyScrollPosition: Binding<ScrollPosition> = .constant(ScrollPosition(idType: String.self))
    ) {
        self.model = model
        self._editor = editor
        self._mapPosition = mapPosition
        self.cameraDidChange = cameraDidChange
        self.defaultCameraSpan = defaultCameraSpan
        self.phoneLocationSample = phoneLocationSample
        self.liveRideSnapshot = liveRideSnapshot
        self.onReturnToLive = onReturnToLive
        self._isEditorSuspended = isEditorSuspended
        self.currentEditorSpotID = currentEditorSpotID
        self.onEditorSpotIDChange = onEditorSpotIDChange
        self._nearbyScrollPosition = nearbyScrollPosition
    }

    private var activeUserCoordinate: MobileMapCoordinateDto? {
        if let sample = phoneLocationSample {
            return MobileMapCoordinateDto(
                latitudeDegrees: sample.latitudeDegrees,
                longitudeDegrees: sample.longitudeDegrees
            )
        }
        return model.userLocation
    }

    var body: some View {
        GeometryReader { presentation in
            let visibleHeight = RideViewportLayout.visibleHeight(
                in: presentation, musicPlayerFrame: musicCompactPlayerFrame)
            locationAwareContent
                .frame(height: visibleHeight, alignment: .top)
                .clipped()
                .contentShape(Rectangle())
                .sheet(item: presentedSheet) { route in
                    switch route {
                    case .details(let item):
                        let spot = currentSpot(for: item)
                        ChargingSpotDetailView(
                            spot: spot,
                            maximumHeight: presentation.size.height,
                            userLocation: activeUserCoordinate,
                            isDeleting: model.pendingWithdrawalIDs.contains(item.id),
                            errorKey: model.error.map(ChargingSpotPresentation.loadErrorKey),
                            onEdit: beginEditing,
                            onDelete: { spot in
                                Task {
                                    if await model.withdraw(spot) { sheetRoute = nil }
                                }
                            }
                        )
                    case .issues:
                        ChargingSyncIssuesView(model: model, onEdit: beginEditingConflict)
                    case .editor(let editor):
                        ChargingSpotEditorView(
                            model: editor,
                            onCancel: cancelEditor,
                            onSuspend: suspendEditor
                        ) { receipt in
                            finishAddingSpot(receipt, coordinate: editor.coordinate)
                        }
                    }
                }
        }
    }

    private var mapLayout: some View {
        VStack(spacing: 0) {
            if let bannerState = Self.activeRideBannerState(for: liveRideSnapshot) {
                ChargingActiveRideBanner(
                    state: bannerState,
                    palette: palette,
                    action: onReturnToLive
                )
                .padding(.horizontal, 16)
                .padding(.top, 4)
                .padding(.bottom, 6)
            }
            controls
            Group {
                if displayMode == .list {
                    VStack(spacing: 0) {
                        spotList
                            .overlay(alignment: .bottomTrailing) {
                                if editor == nil || isEditorSuspended {
                                    addSpotThumbButton
                                        .padding(.trailing, 16)
                                        .padding(.bottom, 16)
                                }
                            }
                        if hasBottomStatusContent || (editor != nil && isEditorSuspended) {
                            chargingBottomDrawer {
                                suspendedDraftBanner
                                status
                            }
                        }
                    }
                } else {
                    GeometryReader { mapArea in
                        let placementIsAccessibilitySize =
                            dynamicTypeSize.isAccessibilitySize && editor?.stage == .moving
                        // Reserve space relative to the map region so the inset stays within its proposal.
                        let usableHeight = mapArea.size.height.isFinite ? max(0, mapArea.size.height) : 0
                        let detailMapInsetHeight = usableHeight * 0.45
                        let showsNearbyDrawer = !placementIsAccessibilitySize && (editor == nil || isEditorSuspended)
                        VStack(spacing: 0) {
                            map
                                .frame(maxWidth: .infinity)
                                .frame(
                                    height: placementIsAccessibilitySize
                                        ? usableHeight * 0.4
                                        : nil
                                )
                                .safeAreaInset(edge: .bottom, spacing: 0) {
                                    if editor?.stage == .details || editor?.stage == .saving, !isEditorSuspended {
                                        Color.clear
                                            .frame(height: detailMapInsetHeight)
                                            .accessibilityHidden(true)
                                    }
                                }
                                .overlay(alignment: .bottom) {
                                    if showsNearbyDrawer {
                                        VStack(spacing: 0) {
                                            HStack {
                                                Spacer(minLength: 0)
                                                recenterThumbButton
                                            }
                                            .padding(.horizontal, 16)
                                            .padding(.bottom, 12)

                                            chargingBottomDrawer {
                                                nearbySpotsDrawerContent(
                                                    maxListHeight: min(230, max(120, usableHeight * 0.34)))
                                            }
                                        }
                                    }
                                }
                            if placementIsAccessibilitySize {
                                ScrollView {
                                    placementControls(isAccessibilitySize: true)
                                }
                                .frame(maxWidth: .infinity)
                                .frame(height: usableHeight * 0.6)
                                .background(palette.canvas)
                                .accessibilityIdentifier("charging.placement.scroll")
                            }
                        }
                        .frame(
                            height: placementIsAccessibilitySize ? usableHeight : nil,
                            alignment: .top
                        )
                        .clipped()
                        .contentShape(Rectangle())
                    }
                }
            }
            .overlay(alignment: .top) {
                if model.isLoading {
                    let loadingShape = RoundedRectangle(cornerRadius: 10, style: .continuous)
                    HStack(spacing: 8) {
                        ProgressView()
                        Text(localizedAppText("charging.status.loading"))
                            .foregroundStyle(palette.ink)
                    }
                    .font(.footnote.weight(.semibold))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(palette.card, in: loadingShape)
                    .overlay {
                        loadingShape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                    }
                    .padding(.top, 8)
                    .allowsHitTesting(false)
                }
            }
        }
    }

    private var queryAwareContent: some View {
        mapLayout
            .task(id: model.queryID) { await model.load() }
            .onChange(of: model.discoveryTarget, initial: true) { _, _ in
                applyPendingDiscoveryTarget()
            }
            .onChange(of: displayMode) { _, mode in
                guard mode == .map else { return }
                if pendingMapSelection {
                    pendingMapSelection = false
                } else if applyPendingDiscoveryTarget() {
                    return
                } else if let camera = mapCameraSnapshot.camera {
                    mapPosition = .camera(camera)
                }
            }
            .onChange(of: model.spots, initial: true) { _, spots in
                let supplies = spots.compactMap(\.input).flatMap(\.supplies)
                knownVoltages.formUnion(ChargingSpotPresentation.voltageOptions(in: supplies))
            }
            .onChange(of: editor == nil) { _, isClosed in
                if isClosed { applyPendingDiscoveryTarget() }
            }
            .onChange(of: model.userLocation) { _, _ in
                applyPendingDiscoveryTarget()
            }
    }

    @discardableResult
    private func applyPendingDiscoveryTarget() -> Bool {
        guard displayMode == .map, editor == nil, !userMovedCamera,
            let origin = model.userLocation,
            let target = model.consumeDiscoveryTarget()
        else { return false }
        mapPosition = .region(ChargingMapCamera.regionIncluding(origin: origin, target: target))
        return true
    }

    private var locationAwareContent: some View {
        queryAwareContent
            .task { model.communitySyncRequested() }
            .task { await followUserLocation() }
            .task(id: countryLookupID) { await resolveEditorCountry() }
            .onChange(of: editor?.stage, editorStageChanged)
            .onChange(of: editor?.latitudeText) { _, _ in recenterEditedCoordinate() }
            .onChange(of: editor?.longitudeText) { _, _ in recenterEditedCoordinate() }
            .onChange(of: phoneLocationSample, initial: true, phoneLocationChanged)
    }

    private var countryLookupID: CountryLookupID? {
        editor.map {
            CountryLookupID(editor: ObjectIdentifier($0), hasLocation: locationSamples.freshLocation() != nil)
        }
    }

    private func resolveEditorCountry() async {
        guard let editor else { return }
        guard let location = locationSamples.freshLocation() else {
            editor.setCountryCode(nil)
            editor.setConnectorChoices(nil)
            return
        }
        let origin = Self.dto(location.coordinate)
        let countryCode = await ChargingCountryLookup.countryCode(at: origin)
        guard !Task.isCancelled else { return }
        editor.setCountryCode(countryCode)
        do {
            let database = try await RustPersistenceStore.open()
            let choices = try await database.chargingConnectorChoicesNear(
                origin: origin, locationCountryCode: countryCode)
            guard !Task.isCancelled else { return }
            editor.setConnectorChoices(choices)
        } catch {
            guard !Task.isCancelled else { return }
            editor.setConnectorChoices(nil)
        }
    }

    private func editorStageChanged(_: ChargingSpotEditorModel.Stage?, _ stage: ChargingSpotEditorModel.Stage?) {
        guard stage == ChargingSpotEditorModel.Stage.moving, let editor else { return }
        visibleCenter = Self.coordinate(editor.coordinate)
        centerMap(on: Self.coordinate(editor.coordinate), span: cameraSpan ?? defaultCameraSpan)
    }

    private func recenterEditedCoordinate() {
        guard let editor, editor.stage == .details, !editor.hasInvalidCoordinate else { return }
        centerMap(on: Self.coordinate(editor.coordinate), span: cameraSpan ?? defaultCameraSpan)
    }

    private func phoneLocationChanged(_: MobilePhoneLocationSampleDto?, _ sample: MobilePhoneLocationSampleDto?) {
        guard let sample, let location = locationSamples.consider(sample, now: Date()) else { return }
        acceptUserLocation(location)
    }

    private var controls: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(spacing: 8) {
                    displayModePicker
                    filterMenu
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            } else {
                HStack(spacing: 12) {
                    displayModePicker
                    Spacer(minLength: 8)
                    filterMenu
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    private var displayModePicker: some View {
        HStack(spacing: 0) {
            displayModeButton(.map)
            displayModeButton(.list)
        }
        .padding(3)
        .background(palette.card, in: Capsule())
        .overlay { Capsule().strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth)) }
    }

    private var addSpotThumbButton: some View {
        let isDisabled =
            (editor != nil && !isEditorSuspended)
            || (visibleCenter == nil && locationSamples.freshLocation(at: Date()) == nil)
        return thumbZoneActionButton(
            systemImage: "plus",
            accessibilityLabel: localizedAppText("charging.add"),
            identifier: "charging.add",
            prominent: true,
            disabled: isDisabled
        ) {
            beginAddingAtCurrentLocation()
        }
    }

    private var drawerAddSpotButton: some View {
        let isDisabled =
            (editor != nil && !isEditorSuspended)
            || (visibleCenter == nil && locationSamples.freshLocation(at: Date()) == nil)
        return Button {
            beginAddingAtCurrentLocation()
        } label: {
            Image(systemName: "plus")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(isDisabled ? palette.mutedInk.opacity(0.55) : palette.ink)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(isDisabled)
        .accessibilityLabel(localizedAppText("charging.add"))
        .accessibilityIdentifier("charging.add")
    }

    private var recenterThumbButton: some View {
        let isDisabled = locationSamples.freshLocation(at: Date()) == nil
        return thumbZoneActionButton(
            systemImage: "location.fill",
            accessibilityLabel: localizedAppText("charging.location.center"),
            identifier: "charging.location.center",
            prominent: false,
            disabled: isDisabled
        ) {
            guard let location = locationSamples.freshLocation(at: Date()) else { return }
            model.cancelAutomaticDiscovery()
            centerMap(on: location.coordinate, span: cameraSpan ?? defaultCameraSpan)
        }
    }

    private func thumbZoneActionButton(
        systemImage: String,
        accessibilityLabel: String,
        identifier: String,
        prominent: Bool,
        disabled: Bool,
        action: @escaping () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let borderWidth = max(1.5, palette.borderWidth)
        let fill: Color = disabled ? palette.elevatedCard : (prominent ? palette.accent : palette.card)
        let foreground: Color =
            disabled ? palette.mutedInk.opacity(0.55) : (prominent ? palette.accentInk : palette.ink)
        let border: Color =
            disabled ? palette.border : (prominent ? palette.accent : palette.ink.opacity(0.45))

        return Button(action: action) {
            Image(systemName: systemImage)
                .font(.system(size: 22, weight: .bold))
                .frame(width: Self.thumbControlSize, height: Self.thumbControlSize)
                .contentShape(shape)
                .accessibilityHidden(true)
        }
        .buttonStyle(.plain)
        .foregroundStyle(foreground)
        .background(fill, in: shape)
        .overlay {
            shape.strokeBorder(border, lineWidth: borderWidth)
        }
        .shadow(color: .black.opacity(0.28), radius: 6, y: 2)
        .disabled(disabled)
        .accessibilityLabel(accessibilityLabel)
        .accessibilityIdentifier(identifier)
    }

    private func chargingBottomDrawer<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        let drawerShape = UnevenRoundedRectangle(
            topLeadingRadius: Self.drawerCornerRadius,
            bottomLeadingRadius: 0,
            bottomTrailingRadius: 0,
            topTrailingRadius: Self.drawerCornerRadius,
            style: .continuous
        )
        let topBorderWidth = max(1.5, palette.borderWidth)
        return VStack(alignment: .leading, spacing: 6) {
            content()
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.canvas, in: drawerShape)
        .overlay(alignment: .top) {
            drawerShape
                .strokeBorder(palette.border, lineWidth: topBorderWidth)
                .mask(alignment: .top) {
                    VStack(spacing: 0) {
                        Rectangle().frame(height: Self.drawerCornerRadius + 2)
                        Spacer(minLength: 0)
                    }
                }
                .allowsHitTesting(false)
        }
        .clipShape(drawerShape)
    }

    private var hasBottomStatusContent: Bool {
        let hasError = (model.error ?? editorLaunchError) != nil
        let isEmpty = model.spots.isEmpty && !model.isLoading
        let hasSelectedFeedback =
            selectedSpotVisibility == .feedback
            && model.selectedSpot?.input != nil
        let hasMore = !model.spots.isEmpty && model.hasMore && !model.limitReached
        let hasCommunityStatus =
            model.communitySyncStatus.messageKey != nil
            || model.communitySyncPendingCount > 0
            || !model.blockedChargingOperations.isEmpty
            || model.blockedOperationsError != nil
            || model.communitySyncStatus.needsReview
        return hasError || isEmpty || model.limitReached || hasSelectedFeedback
            || hasMore || hasCommunityStatus || model.voteError != nil
    }

    private func displayModeButton(_ mode: DisplayMode) -> some View {
        let selected = displayMode == mode
        let key = mode == .map ? "charging.view.map" : "charging.view.list"
        return Button {
            displayMode = mode
        } label: {
            Text(localizedAppText(key))
                .font(.callout.weight(selected ? .bold : .medium))
                .foregroundStyle(selected ? palette.ink : palette.mutedInk)
                .frame(minWidth: 64, maxWidth: .infinity, minHeight: 44)
                .background(selected ? palette.canvas : .clear, in: Capsule())
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(editor != nil && !isEditorSuspended)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityRemoveTraits(selected ? [] : .isSelected)
        .accessibilityIdentifier(key)
    }

    private var filterMenu: some View {
        Menu {
            Menu(localizedAppText("charging.filter.cost")) {
                filterButton("charging.filter.all", selected: model.filter.cost == nil) { $0.cost = nil }
                filterButton("charging.cost.free", selected: model.filter.cost == .free) { $0.cost = .free }
                filterButton("charging.cost.paid", selected: model.filter.cost == .paid) { $0.cost = .paid }
            }
            Menu(localizedAppText("charging.filter.venue")) {
                filterButton("charging.filter.all", selected: model.filter.venue == nil) { $0.venue = nil }
                venueOption(.restaurant, key: "charging.venue.restaurant")
                venueOption(.cafe, key: "charging.venue.cafe")
                venueOption(.bar, key: "charging.venue.bar")
                venueOption(.evChargingStation, key: "charging.venue.ev")
                venueOption(.other, key: "charging.venue.other")
            }
            Menu(localizedAppText("charging.filter.connector")) {
                filterButton("charging.filter.all", selected: model.filter.connector == nil) { $0.connector = nil }
                ForEach(ChargingSpotPresentation.connectorOptions, id: \.key) { option in
                    filterButton(option.key, selected: model.filter.connector == option.value) {
                        $0.connector = option.value
                    }
                }
            }
            Menu(localizedAppText("charging.filter.voltage")) {
                filterButton("charging.filter.all", selected: model.filter.voltageVolts == nil) {
                    $0.voltageVolts = nil
                }
                ForEach(knownVoltages.sorted(), id: \.self) { voltage in
                    Button("\(voltage) V") { updateFilter { $0.voltageVolts = voltage } }
                }
            }
        } label: {
            Label(localizedAppText("charging.filter.title"), systemImage: "line.3.horizontal.decrease")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(palette.ink)
                .padding(.horizontal, 14)
                .frame(minWidth: 44, minHeight: 44)
                .background(palette.card, in: Capsule())
                .overlay {
                    Capsule().strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }
        }
        .accessibilityIdentifier("charging.filters")
    }

    private func venueOption(_ venue: MobileChargingVenueDto, key: String) -> some View {
        filterButton(key, selected: model.filter.venue == venue) { $0.venue = venue }
    }

    private func filterButton(_ key: String, selected: Bool, change: @escaping (inout MobileChargingFilterDto) -> Void)
        -> some View
    {
        Button {
            updateFilter(change)
        } label: {
            if selected { Label(localizedAppText(key), systemImage: "checkmark") } else { Text(localizedAppText(key)) }
        }
    }

    private func updateFilter(_ change: (inout MobileChargingFilterDto) -> Void) {
        var filter = model.filter
        change(&filter)
        model.setFilter(filter)
    }

    private var selectedSpotVisibility: ChargingSpotPresentation.SavedSelectionVisibility {
        let selected = model.selectedSpot
        let hasValidInput =
            selected?.input.map {
                CLLocationCoordinate2DIsValid(Self.coordinate($0.coordinate))
            } ?? false
        let hasVisibleStatus = selected.map { $0.status == .queued || $0.status == .published } ?? false
        let filter = model.filter
        return ChargingSpotPresentation.savedSelectionVisibility(
            selectedID: selected?.id,
            pageIDs: model.spots.map(\.id),
            hasValidInput: hasValidInput,
            hasVisibleStatus: hasVisibleStatus,
            filtersAreEmpty: filter.cost == nil && filter.connector == nil
                && filter.voltageVolts == nil && filter.venue == nil
        )
    }

    private var map: some View {
        let selected = model.selectedSpot
        let selectedVisibility = selectedSpotVisibility
        let selectionIsOnMap = selectedVisibility == .page || selectedVisibility == .separateAnnotation
        let spots = model.spots
        let _ = cameraRevision
        return MapReader { proxy in
            Map(
                position: $mapPosition, interactionModes: [.pan, .zoom],
                selection: Binding<String?>(
                    get: { selectionIsOnMap ? model.selectedSpot?.id : nil },
                    set: { id in
                        // Filtered-out and moderated selections remain available in details.
                        if id != nil || selectionIsOnMap {
                            let changed = model.selectedSpot?.id != id
                            model.select(id: id)
                            if changed, let id, let spot = model.spots.first(where: { $0.id == id }) {
                                openSpotDetails(spot)
                            }
                        }
                    }
                )
            ) {
                UserAnnotation()
                ForEach(spots, id: \.id) { spot in
                    if let input = spot.input {
                        Annotation(
                            input.name ?? ChargingSpotPresentation.unknownName,
                            coordinate: CLLocationCoordinate2D(
                                latitude: input.coordinate.latitudeDegrees,
                                longitude: input.coordinate.longitudeDegrees
                            ), anchor: .bottom
                        ) {
                            pinButton(spot, selected: selected?.id == spot.id)
                        }
                        .tag(spot.id)
                        .annotationTitles(.hidden)
                    }
                }
                if selectedVisibility == .separateAnnotation, let selected, let input = selected.input {
                    Annotation(
                        input.name ?? ChargingSpotPresentation.unknownName,
                        coordinate: Self.coordinate(input.coordinate),
                        anchor: .bottom
                    ) {
                        pinButton(selected, selected: true)
                    }
                    .tag(selected.id)
                    .annotationTitles(.hidden)
                }
                if let editor, editor.stage == .details || editor.stage == .saving {
                    Annotation(
                        localizedAppText("charging.placement.title"),
                        coordinate: Self.coordinate(editor.coordinate),
                        anchor: .bottom
                    ) {
                        ChargingPlacementPin()
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                    .annotationTitles(.hidden)
                }
            }
            .accessibilityLabel(localizedAppText("charging.map.label"))
            .mapStyle(.standard(elevation: .flat, pointsOfInterest: .excludingAll, showsTraffic: false))
            .onChange(of: model.selectedSpot?.id, initial: true) { _, _ in
                selectedPopupHeight = 154
            }
            .onMapCameraChange(frequency: .continuous) { context in
                mapCameraSnapshot.capture(context.camera)
                if selected != nil { cameraRevision &+= 1 }
                if editor?.stage == .moving {
                    visibleCenter = context.region.center
                    editor?.move(to: Self.dto(context.region.center))
                }
            }
            .onMapCameraChange(frequency: .onEnd, cameraChanged)
            .overlay {
                if editor?.stage == .moving {
                    ChargingPlacementPin()
                        .offset(y: -27)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .overlay(alignment: .bottom) {
                if editor?.stage == .moving && !dynamicTypeSize.isAccessibilitySize {
                    placementControls(isAccessibilitySize: false)
                }
            }
            .overlay {
                GeometryReader { geometry in
                    if case nil = sheetRoute, editor == nil || isEditorSuspended, let selected,
                        let input = selected.input,
                        selectionIsOnMap,
                        let point = proxy.convert(
                            CLLocationCoordinate2D(
                                latitude: input.coordinate.latitudeDegrees,
                                longitude: input.coordinate.longitudeDegrees
                            ),
                            to: .local
                        ),
                        CGRect(origin: .zero, size: geometry.size).contains(point)
                    {
                        let belowTop = point.y + 8
                        let top: CGFloat =
                            belowTop + selectedPopupHeight <= geometry.size.height - 8
                            ? belowTop
                            : max(8, point.y - pinHeight - 8 - selectedPopupHeight)
                        let panelWidth =
                            dynamicTypeSize.isAccessibilitySize
                            ? max(0, geometry.size.width - 24)
                            : 180
                        votePanel(selected, panelWidth: panelWidth)
                            .onGeometryChange(for: CGFloat.self) { proxy in
                                proxy.size.height
                            } action: { height in
                                if selectedPopupHeight != height { selectedPopupHeight = height }
                            }
                            .position(
                                x: ChargingMapCamera.popupCenterX(
                                    pinX: point.x, mapWidth: geometry.size.width, panelWidth: panelWidth
                                ),
                                y: top + selectedPopupHeight / 2
                            )
                    }
                }
            }
        }
    }

    private var presentedSheet: Binding<SheetRoute?> {
        Binding(
            get: {
                if let editor, editor.stage != .moving, !isEditorSuspended { return .editor(editor) }
                return sheetRoute
            },
            set: { route in
                guard let route else {
                    if let editor, editor.stage != .moving, !isEditorSuspended {
                        // Preserve unsaved/offline draft when dismissed interactively instead of discarding.
                        isEditorSuspended = true
                    }
                    sheetRoute = nil
                    return
                }
                if case .editor = route {
                    isEditorSuspended = false
                    sheetRoute = nil
                } else {
                    sheetRoute = route
                }
            }
        )
    }

    private func placementControls(isAccessibilitySize: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        return VStack(spacing: 12) {
            Text(localizedAppText("charging.placement.title"))
                .font(.headline.weight(.bold))
                .foregroundStyle(palette.ink)
                .accessibilityIdentifier("charging.placement.title")
            Text(localizedAppText("charging.placement.instructions"))
                .font(.footnote)
                .foregroundStyle(palette.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
                .multilineTextAlignment(.leading)
                .accessibilityIdentifier("charging.placement.instructions")
            if isAccessibilitySize {
                placementActions(fullWidth: true)
                useMyLocationButton
            } else {
                useMyLocationButton
                placementActions(fullWidth: false)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(palette.canvas, in: shape)
        .overlay {
            shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
        }
        .padding(8)
    }

    private var useMyLocationButton: some View {
        let isDisabled = locationSamples.freshLocation() == nil
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button {
            guard let location = locationSamples.freshLocation() else { return }
            editor?.move(to: Self.dto(location.coordinate))
            visibleCenter = location.coordinate
            centerMap(on: location.coordinate, span: cameraSpan ?? defaultCameraSpan)
        } label: {
            Label(localizedAppText("charging.placement.use_my_location"), systemImage: "location.fill")
                .font(.subheadline.weight(.bold))
                .foregroundStyle(isDisabled ? palette.mutedInk.opacity(0.55) : palette.ink)
                .frame(maxWidth: .infinity, minHeight: Self.thumbControlSize)
                .padding(.horizontal, 12)
                .background(isDisabled ? palette.elevatedCard : palette.card, in: shape)
                .overlay {
                    shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .disabled(isDisabled)
        .accessibilityIdentifier("charging.placement.use-my-location")
    }

    private func placementActions(fullWidth: Bool) -> some View {
        Group {
            if fullWidth {
                VStack(spacing: 12) {
                    cancelPlacementButton
                    confirmPlacementButton
                }
            } else {
                HStack(spacing: 12) {
                    cancelPlacementButton
                    confirmPlacementButton
                }
            }
        }
    }

    private var cancelPlacementButton: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button {
            cancelEditor()
        } label: {
            Text(localizedAppText("charging.editor.cancel"))
                .font(.headline.weight(.bold))
                .foregroundStyle(palette.ink)
                .frame(maxWidth: .infinity, minHeight: Self.thumbControlSize)
                .padding(.horizontal, 12)
                .background(palette.card, in: shape)
                .overlay {
                    shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("charging.placement.cancel")
    }

    private var confirmPlacementButton: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button {
            if let visibleCenter { editor?.move(to: Self.dto(visibleCenter)) }
            editor?.confirmLocation()
        } label: {
            Text(localizedAppText("charging.placement.confirm"))
                .font(.headline.weight(.bold))
                .foregroundStyle(palette.accentInk)
                .frame(maxWidth: .infinity, minHeight: Self.thumbControlSize)
                .padding(.horizontal, 12)
                .background(palette.accent, in: shape)
                .overlay {
                    shape.strokeBorder(palette.accent, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("charging.placement.confirm")
    }

    private func cameraChanged(_ context: MapCameraUpdateContext) {
        visibleCenter = context.region.center
        cameraSpan = context.region.span
        mapCameraSnapshot.capture(context.camera)
        if mapPosition.positionedByUser {
            userMovedCamera = true
            model.cancelAutomaticDiscovery()
            cameraDidChange(context)
        }
        if editor?.stage == .moving {
            editor?.move(to: Self.dto(context.region.center))
        } else if let bounds = RideMapCanvasView.geoBounds(for: context.region) {
            model.setViewport(bounds)
        }
    }

    private func beginPlacement(at coordinate: CLLocationCoordinate2D) {
        guard editor == nil, CLLocationCoordinate2DIsValid(coordinate) else { return }
        model.cancelAutomaticDiscovery()
        model.deselect()
        if displayMode == .list { pendingMapSelection = true }
        displayMode = .map
        sheetRoute = nil
        isEditorSuspended = false
        onEditorSpotIDChange(nil)
        editor = ChargingSpotEditorModel(coordinate: Self.dto(coordinate), inputLocale: locale)
        centerMap(on: coordinate, span: cameraSpan ?? defaultCameraSpan)
        visibleCenter = coordinate
    }

    private func beginAddingAtCurrentLocation() {
        if editor != nil, isEditorSuspended, currentEditorSpotID == nil {
            isEditorSuspended = false
            sheetRoute = nil
            return
        }
        let coordinate = locationSamples.freshLocation(at: Date())?.coordinate ?? visibleCenter
        guard let coordinate, CLLocationCoordinate2DIsValid(coordinate) else { return }
        beginPlacement(at: coordinate)
    }

    private func finishAddingSpot(_ receipt: MobileChargingWriteReceiptDto, coordinate: MobileMapCoordinateDto) {
        let isNewSpot = editor?.isEditing == false
        sheetRoute = nil
        editor = nil
        isEditorSuspended = false
        onEditorSpotIDChange(nil)
        centerMap(on: Self.coordinate(coordinate), span: cameraSpan ?? defaultCameraSpan)
        if isNewSpot {
            model.setFilter(MobileChargingFilterDto(cost: nil, connector: nil, voltageVolts: nil, venue: nil))
        }
        Task {
            await model.refreshSavedSpot(id: receipt.id)
            model.communitySyncRequested()
        }
    }

    private func beginEditing(_ spot: MobileChargingSpotDto) {
        if editor != nil, isEditorSuspended, currentEditorSpotID == spot.id {
            isEditorSuspended = false
            sheetRoute = nil
            return
        }
        editorLaunchError = nil
        Task {
            do {
                let database = try await RustPersistenceStore.open()
                guard
                    let editor = ChargingSpotEditorModel(
                        spot: spot,
                        inputLocale: locale,
                        reloadLatest: { try await database.chargingSpot(id: spot.id) },
                        save: { fields, revision in
                            guard let revision else { throw MobileChargingError.Conflict }
                            return try await database.editChargingSpot(
                                id: spot.id, expectedRevision: revision, fields: fields)
                        }
                    )
                else { return }
                model.cancelAutomaticDiscovery()
                if displayMode == .list {
                    pendingMapSelection = true
                    displayMode = .map
                }
                self.isEditorSuspended = false
                self.onEditorSpotIDChange(spot.id)
                self.editor = editor
                sheetRoute = nil
            } catch {
                editorLaunchError = error as? MobileChargingError ?? .StorageFailure
            }
        }
    }

    private func beginEditingConflict(_ issue: MobileChargingSyncConflictDto) async throws {
        guard issue.action.editsFields, let draft = issue.input else { throw MobileChargingError.NotFound }
        let database = try await RustPersistenceStore.open()
        let editor = ChargingSpotEditorModel(
            draft: draft,
            inputLocale: locale,
            expectedRevision: issue.localRevision,
            reloadLatest: { try await database.chargingSpot(id: issue.id) },
            save: { fields, revision in
                guard let revision else { throw MobileChargingError.Conflict }
                return try await database.replaceBlockedChargingOperation(
                    operationId: issue.operationId,
                    expectedLocalRevision: revision,
                    fields: fields)
            })
        self.isEditorSuspended = false
        self.onEditorSpotIDChange(issue.id)
        self.editor = editor
        sheetRoute = nil
    }

    private func suspendEditor() {
        isEditorSuspended = true
        sheetRoute = nil
    }

    private func cancelEditor() {
        sheetRoute = nil
        editor = nil
        isEditorSuspended = false
        onEditorSpotIDChange(nil)
    }

    private func openSpotDetails(_ spot: MobileChargingSpotDto) {
        model.select(spot)
        sheetRoute = .details(DetailItem(spot))
    }

    private func centerMap(on coordinate: CLLocationCoordinate2D, span: MKCoordinateSpan) {
        guard
            let region = RideMapPresentationState.localRegion(
                center: coordinate, longitudeDelta: span.longitudeDelta
            )
        else { return }
        mapPosition = .region(region)
    }

    private func followUserLocation() async {
        do {
            for try await update in CLLocationUpdate.liveUpdates() {
                guard !Task.isCancelled else { return }
                guard let location = update.location,
                    locationSamples.consider(location, now: Date()) != nil
                else { continue }
                acceptUserLocation(location)
            }
        } catch {
            // Location permission and availability are handled by the system map.
            // Browsing and placing a spot still work without a location fix.
        }
    }

    private func acceptUserLocation(_ location: CLLocation) {
        var shouldCenter = model.userLocation == nil && !userMovedCamera && (editor == nil || isEditorSuspended)
        #if DEBUG
            // Keep fixture pins in view; Add spot still uses the real location sample.
            shouldCenter = shouldCenter && !CutoutUITestChargingFixture.isEnabled
        #endif
        if shouldCenter {
            centerMap(on: location.coordinate, span: cameraSpan ?? defaultCameraSpan)
        }
        model.setUserLocation(Self.dto(location.coordinate))
    }

    private static func coordinate(_ dto: MobileMapCoordinateDto) -> CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: dto.latitudeDegrees, longitude: dto.longitudeDegrees)
    }

    private static func dto(_ coordinate: CLLocationCoordinate2D) -> MobileMapCoordinateDto {
        MobileMapCoordinateDto(latitudeDegrees: coordinate.latitude, longitudeDegrees: coordinate.longitude)
    }

    private func pinButton(_ spot: MobileChargingSpotDto, selected: Bool) -> some View {
        let cost =
            spot.input.map { localizedAppText($0.cost == .free ? "charging.cost.free" : "charging.cost.paid") }
            ?? localizedAppText("charging.value.unknown")
        return Button {
            openSpotDetails(spot)
        } label: {
            ZStack(alignment: .top) {
                ChargingPinShape(tailHeight: pinTailHeight)
                    .fill(pinColor(for: spot))
                    .overlay {
                        ChargingPinShape(tailHeight: pinTailHeight).stroke(.white, lineWidth: 2.5)
                    }
                HStack(spacing: 6) {
                    Image(systemName: markerSymbol(for: spot))
                        .font(.body.weight(.semibold))
                    Text(cost)
                        .font(.caption.weight(.bold))
                        .fixedSize()
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 11)
                .frame(minWidth: 64, minHeight: pinHeight - pinTailHeight)
            }
            .fixedSize(horizontal: true, vertical: false)
            .frame(height: pinHeight)
            .overlay {
                if selected {
                    ChargingPinShape(tailHeight: pinTailHeight)
                        .stroke(Color.yellow, lineWidth: 3)
                        .padding(-4)
                }
            }
            .contentShape(ChargingPinShape(tailHeight: pinTailHeight))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(spot.input?.name ?? ChargingSpotPresentation.unknownName), \(cost)")
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityRemoveTraits(selected ? [] : .isSelected)
        .accessibilityIdentifier("charging.pin.\(spot.id)")
    }

    private func votePanel(_ spot: MobileChargingSpotDto, panelWidth: CGFloat) -> some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return VStack(spacing: 6) {
            HStack(alignment: .top) {
                if let note = spot.input?.accessNote, !note.isEmpty {
                    Text(note)
                        .font(.footnote)
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(2)
                        .truncationMode(.tail)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityIdentifier("charging.selected.access-note")
                } else {
                    Spacer(minLength: 0)
                }
                Button(action: model.deselect) {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(palette.mutedInk)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(localizedAppText("charging.selected.close"))
                .accessibilityIdentifier("charging.selected.close")
            }
            HStack(spacing: 8) {
                voteButton(spot, vote: .up, count: spot.votesUp, key: "charging.vote.up")
                voteButton(spot, vote: .down, count: spot.votesDown, key: "charging.vote.down")
            }
            if model.pendingVoteIDs.contains(spot.id) || spot.pendingVote {
                Text(localizedAppText("charging.vote.queued"))
                    .font(.caption)
                    .foregroundStyle(palette.mutedInk)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("charging.pending-vote")
            }
            Button {
                sheetRoute = .details(DetailItem(spot))
            } label: {
                HStack {
                    Text(localizedAppText("charging.details.button"))
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.right")
                }
                .font(.callout.weight(.semibold))
                .foregroundStyle(palette.ink)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(localizedAppText("charging.details.open"))
            .accessibilityIdentifier("charging.details.open")
        }
        .padding(10)
        .frame(width: panelWidth)
        .fixedSize(horizontal: false, vertical: true)
        .background(palette.card, in: shape)
        .overlay {
            shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
        }
        .shadow(color: .black.opacity(0.24), radius: 8, y: 3)
    }

    private func voteButton(
        _ spot: MobileChargingSpotDto,
        vote: MobileChargingVoteDto,
        count: UInt64,
        key: String
    ) -> some View {
        let selected = spot.vote == vote
        return Button {
            Task { await model.vote(vote, forSpotID: spot.id) }
        } label: {
            ZStack(alignment: .topTrailing) {
                HStack(spacing: 7) {
                    Image(systemName: voteSymbol(vote))
                        .font(.system(size: 16, weight: .semibold))
                    if spot.remoteId != nil { Text("\(count)") }
                }
                .font(.callout.weight(.semibold))
                .foregroundStyle(selected ? voteTint(vote) : palette.ink)
                .frame(maxWidth: .infinity, minHeight: 44)
                if model.pendingVoteIDs.contains(spot.id) {
                    ProgressView().controlSize(.mini).offset(x: -2, y: 2)
                }
            }
            .background(palette.elevatedCard, in: Capsule())
            .overlay {
                Capsule().stroke(selected ? voteTint(vote) : palette.border, lineWidth: selected ? 2 : 1)
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(model.pendingVoteIDs.contains(spot.id))
        .accessibilityLabel(localizedAppText(key))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityRemoveTraits(selected ? [] : .isSelected)
        .accessibilityValue(
            ChargingSpotPresentation.voteAccessibilityValue(
                count: spot.remoteId == nil ? nil : count,
                selected: selected,
                locale: locale
            )
        )
        .accessibilityIdentifier(key)
    }

    private func pinColor(for spot: MobileChargingSpotDto) -> Color {
        let free = spot.input?.cost == .free
        if colorScheme == .dark {
            return free
                ? Color(red: 32.0 / 255, green: 115.0 / 255, blue: 66.0 / 255)
                : Color(red: 128.0 / 255, green: 92.0 / 255, blue: 19.0 / 255)
        }
        return free
            ? Color(red: 0, green: 97.0 / 255, blue: 41.0 / 255)
            : Color(red: 122.0 / 255, green: 74.0 / 255, blue: 0)
    }

    private func voteTint(_ vote: MobileChargingVoteDto) -> Color {
        vote == .up ? palette.safe : palette.alert
    }

    private func markerSymbol(for spot: MobileChargingSpotDto) -> String {
        switch spot.input?.venue {
        case .restaurant: "fork.knife"
        case .cafe: "cup.and.saucer.fill"
        case .bar: "wineglass.fill"
        case .evChargingStation: "ev.charger.fill"
        case .other, nil: "powerplug.fill"
        }
    }

    private func voteSymbol(_ vote: MobileChargingVoteDto) -> String {
        switch vote {
        case .up: "checkmark"
        case .down: "xmark"
        }
    }

    @ViewBuilder
    private func nearbySpotsDrawerContent(maxListHeight: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .center, spacing: 12) {
                Text(localizedAppText("charging.drawer.title"))
                    .font(.title3.weight(.bold))
                    .foregroundStyle(palette.ink)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                drawerAddSpotButton
            }

            suspendedDraftBanner

            if !model.spots.isEmpty {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: 0) {
                        ForEach(model.spots, id: \.id) { spot in
                            nearbySpotRow(spot)
                                .id(spot.id)
                            if spot.id != model.spots.last?.id {
                                Divider()
                                    .background(palette.border)
                            }
                        }
                    }
                    .scrollTargetLayout()
                }
                .scrollPosition($nearbyScrollPosition)
                .frame(maxHeight: maxListHeight)
                .accessibilityIdentifier("charging.nearby.list")
            }

            status
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("charging.nearby.drawer")
    }

    private func nearbySpotRow(_ spot: MobileChargingSpotDto) -> some View {
        let isSelected = model.selectedSpot?.id == spot.id
        let title = spot.input?.name ?? ChargingSpotPresentation.unknownName
        let subtitle = nearbySubtitle(for: spot)

        return Button {
            openSpotDetails(spot)
        } label: {
            HStack(spacing: 12) {
                Image(systemName: "bolt.fill")
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .frame(width: 24, height: 24)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(palette.ink)
                        .lineLimit(1)
                    Text(subtitle)
                        .font(.caption)
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
                    .accessibilityHidden(true)
            }
            .padding(.vertical, 10)
            .padding(.horizontal, 6)
            .frame(minHeight: 48, alignment: .leading)
            .background(
                isSelected ? palette.elevatedCard : .clear,
                in: RoundedRectangle(cornerRadius: 10, style: .continuous)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityIdentifier("charging.nearby.row.\(spot.id)")
    }

    private func nearbySubtitle(for spot: MobileChargingSpotDto) -> String {
        var parts = [String]()
        if let input = spot.input {
            if let outletsText = ChargingSpotPresentation.outletsSummaryText(for: input.supplies) {
                parts.append(outletsText)
            }
            if let distanceText = ChargingSpotPresentation.distanceText(
                from: activeUserCoordinate,
                to: input.coordinate
            ) {
                parts.append(distanceText)
            }
            if parts.isEmpty {
                parts.append(localizedAppText(input.cost == .free ? "charging.cost.free" : "charging.cost.paid"))
            }
        } else {
            parts.append(localizedAppText("charging.value.unknown"))
        }
        return parts.joined(separator: " · ")
    }

    @ViewBuilder
    private var suspendedDraftBanner: some View {
        if let editor, isEditorSuspended {
            let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(localizedAppText("charging.draft.unsaved_title"))
                        .font(.caption.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    Text(
                        ChargingSpotPresentation.conflictName(
                            editor.name.isEmpty ? nil : editor.name
                        )
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(palette.ink)
                    .lineLimit(1)
                }
                Spacer(minLength: 8)
                Button(localizedAppText("charging.draft.resume")) {
                    isEditorSuspended = false
                }
                .font(.caption.weight(.bold))
                .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                .padding(.horizontal, 12)
                .frame(minHeight: 36)
                .background(RideMapHorizonColors.warmApricotFill, in: Capsule())
                .buttonStyle(.plain)
                .accessibilityIdentifier("charging.draft.resume")

                Button(localizedAppText("charging.draft.discard")) {
                    cancelEditor()
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
                .frame(minHeight: 36)
                .buttonStyle(.plain)
                .accessibilityIdentifier("charging.draft.discard")
            }
            .padding(10)
            .background(palette.card, in: shape)
            .overlay {
                shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
            }
            .accessibilityIdentifier("charging.draft.banner")
        }
    }

    private var spotList: some View {
        ScrollView(.vertical, showsIndicators: false) {
            LazyVStack(spacing: 8) {
                ForEach(model.spots, id: \.id) { spot in
                    let isSelected = model.selectedSpot?.id == spot.id
                    Button {
                        openSpotDetails(spot)
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: "bolt.fill")
                                .font(.body.weight(.bold))
                                .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(spot.input?.name ?? ChargingSpotPresentation.unknownName)
                                    .font(.headline)
                                    .foregroundStyle(palette.ink)
                                Text(nearbySubtitle(for: spot))
                                    .font(.caption)
                                    .foregroundStyle(palette.mutedInk)
                                if let note = spot.input?.accessNote, !note.isEmpty {
                                    Text(note)
                                        .font(.subheadline)
                                        .foregroundStyle(palette.mutedInk)
                                        .lineLimit(2)
                                }
                            }
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(palette.mutedInk)
                                .accessibilityHidden(true)
                        }
                        .padding(12)
                        .background(
                            isSelected ? palette.elevatedCard : palette.card,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                        .overlay {
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(
                                    isSelected ? RideMapHorizonColors.warmApricotFill : palette.border,
                                    lineWidth: max(1, palette.borderWidth)
                                )
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("charging.list.row.\(spot.id)")
                    .id(spot.id)
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
        .scrollPosition($listScrollPosition)
    }

    @ViewBuilder private var status: some View {
        if let error = model.error ?? editorLaunchError {
            statusRow(ChargingSpotPresentation.loadErrorKey(error), retry: model.error != nil)
        } else if model.spots.isEmpty && !model.isLoading {
            Button(localizedAppText("charging.status.empty"), action: beginAddingAtCurrentLocation)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(palette.ink)
                .frame(minHeight: 44)
                .accessibilityIdentifier("charging.empty.add")
        } else if model.limitReached {
            Text(localizedAppText("charging.status.limit"))
                .font(.footnote.weight(.medium))
                .foregroundStyle(palette.mutedInk)
                .padding(.vertical, 4)
        }
        if selectedSpotVisibility == .feedback, let spot = model.selectedSpot, let input = spot.input {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(localizedAppText("charging.spot.selected.label"))
                        .font(.caption.weight(.medium))
                        .foregroundStyle(palette.mutedInk)
                    Text(ChargingSpotPresentation.conflictName(input.name))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(palette.ink)
                        .lineLimit(2)
                }
                Spacer(minLength: 8)
                Button(localizedAppText("charging.details.button")) {
                    sheetRoute = .details(DetailItem(spot))
                }
                .font(.subheadline.weight(.bold))
                .foregroundStyle(palette.accent)
                .frame(minHeight: 44)
                .accessibilityIdentifier("charging.saved-selection.details")
            }
            .padding(.vertical, 2)
        }
        if !model.spots.isEmpty && model.hasMore && !model.limitReached {
            Button(localizedAppText("charging.load_more")) { Task { await model.loadMore() } }
                .font(.subheadline.weight(.bold))
                .foregroundStyle(palette.accent)
                .frame(minHeight: 44)
        }
        ChargingCommunityStatusView(model: model) {
            sheetRoute = .issues
        }
        if let error = model.voteError {
            Text(localizedAppText(ChargingSpotPresentation.voteErrorKey(error)))
                .font(.footnote.weight(.medium))
                .foregroundStyle(palette.warningInk)
                .padding(.vertical, 4)
        }
    }

    private func currentSpot(for item: DetailItem) -> MobileChargingSpotDto {
        if let spot = model.spots.first(where: { $0.id == item.id }) { return spot }
        if let spot = model.selectedSpot, spot.id == item.id { return spot }
        return item.fallback
    }

    private func statusRow(_ key: String, retry: Bool) -> some View {
        HStack {
            Text(localizedAppText(key))
                .foregroundStyle(palette.warningInk)
            if retry {
                Button(localizedAppText("charging.retry")) { Task { await model.load() } }
                    .fontWeight(.bold)
                    .foregroundStyle(palette.accent)
            }
        }
        .font(.footnote.weight(.semibold))
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

struct ChargingActiveRideBanner: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let state: ChargingMapContentView.ActiveRideBannerState
    let palette: RideCockpitPaletteTokens
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let statusColor = state.isPaused ? palette.caution : palette.safe
        let statusText = localizedAppText(state.isPaused ? "ride_map.status.paused" : "ride_map.status.recording")

        return Button(action: action) {
            Group {
                if dynamicTypeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 6) {
                        statusHeader(statusColor: statusColor, statusText: statusText)
                        metricsText
                        liveJumpBadge
                    }
                } else {
                    HStack(spacing: 10) {
                        statusHeader(statusColor: statusColor, statusText: statusText)
                        metricsText
                        Spacer(minLength: 6)
                        liveJumpBadge
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
            .background(palette.card, in: shape)
            .overlay {
                shape.strokeBorder(statusColor, lineWidth: max(1.5, palette.borderWidth))
            }
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
            localizedAppText(
                "charging.recording_banner.accessibility",
                statusText,
                state.elapsedSpokenValue,
                state.distanceText
            )
        )
        .accessibilityHint(localizedAppText("ride_map.return_live"))
        .accessibilityIdentifier("charging.recording-banner")
    }

    private func statusHeader(statusColor: Color, statusText: String) -> some View {
        HStack(spacing: 6) {
            Image(systemName: state.isPaused ? "pause.circle.fill" : "record.circle.fill")
                .font(.system(size: 16, weight: .bold))
                .foregroundStyle(statusColor)
                .accessibilityHidden(true)
            Text(statusText)
                .font(.subheadline.weight(.bold))
                .foregroundStyle(palette.ink)
                .fixedSize(horizontal: true, vertical: false)
        }
    }

    private var metricsText: some View {
        Text("\(state.elapsedText) · \(state.distanceText)")
            .font(.subheadline.weight(.semibold).monospacedDigit())
            .foregroundStyle(palette.mutedInk)
            .lineLimit(1)
            .minimumScaleFactor(0.85)
    }

    private var liveJumpBadge: some View {
        HStack(spacing: 4) {
            Text(localizedAppText("ride_map.mode.live"))
                .font(.caption.weight(.bold))
            Image(systemName: "chevron.right")
                .font(.caption2.weight(.bold))
                .accessibilityHidden(true)
        }
        .foregroundStyle(palette.accentInk)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(palette.accent, in: Capsule())
    }
}

private struct ChargingPinShape: Shape {
    let tailHeight: CGFloat

    func path(in rect: CGRect) -> Path {
        let bottom = rect.maxY - tailHeight
        let radius = min(rect.width / 2, bottom / 2)
        let center = rect.midX
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + radius, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - radius, y: rect.minY))
        path.addQuadCurve(
            to: CGPoint(x: rect.maxX, y: rect.minY + radius),
            control: CGPoint(x: rect.maxX, y: rect.minY)
        )
        path.addLine(to: CGPoint(x: rect.maxX, y: bottom - radius))
        path.addQuadCurve(
            to: CGPoint(x: rect.maxX - radius, y: bottom),
            control: CGPoint(x: rect.maxX, y: bottom)
        )
        path.addLine(to: CGPoint(x: center + 6, y: bottom))
        path.addQuadCurve(
            to: CGPoint(x: center, y: rect.maxY),
            control: CGPoint(x: center + 4, y: bottom + tailHeight * 0.65)
        )
        path.addQuadCurve(
            to: CGPoint(x: center - 6, y: bottom),
            control: CGPoint(x: center - 4, y: bottom + tailHeight * 0.65)
        )
        path.addLine(to: CGPoint(x: rect.minX + radius, y: bottom))
        path.addQuadCurve(
            to: CGPoint(x: rect.minX, y: bottom - radius),
            control: CGPoint(x: rect.minX, y: bottom)
        )
        path.addLine(to: CGPoint(x: rect.minX, y: rect.minY + radius))
        path.addQuadCurve(
            to: CGPoint(x: rect.minX + radius, y: rect.minY),
            control: CGPoint(x: rect.minX, y: rect.minY)
        )
        path.closeSubpath()
        return path
    }
}

/// The point stays at the selected coordinate while the map moves beneath it.
private struct ChargingPlacementPin: View {
    var body: some View {
        ZStack(alignment: .top) {
            ChargingPlacementPinShape()
                .fill(.yellow)
                .overlay { ChargingPlacementPinShape().stroke(.white, lineWidth: 3) }
            Image(systemName: "bolt.fill")
                .font(.system(size: 20, weight: .bold))
                .foregroundStyle(.black)
                .padding(.top, 11)
        }
        .frame(width: 44, height: 54)
        .shadow(color: .black.opacity(0.3), radius: 3, y: 2)
    }
}

private struct ChargingPlacementPinShape: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.midX, y: rect.maxY))
        path.addCurve(
            to: CGPoint(x: rect.minX, y: rect.minY + rect.width / 2),
            control1: CGPoint(x: rect.minX + rect.width * 0.2, y: rect.maxY * 0.7),
            control2: CGPoint(x: rect.minX, y: rect.maxY * 0.6))
        path.addArc(
            center: CGPoint(x: rect.midX, y: rect.minY + rect.width / 2),
            radius: rect.width / 2, startAngle: .degrees(180), endAngle: .degrees(0), clockwise: false)
        path.addCurve(
            to: CGPoint(x: rect.midX, y: rect.maxY),
            control1: CGPoint(x: rect.maxX, y: rect.maxY * 0.6),
            control2: CGPoint(x: rect.maxX - rect.width * 0.2, y: rect.maxY * 0.7))
        path.closeSubpath()
        return path
    }
}
