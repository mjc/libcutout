import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct ShareRoutePrivacySettingsView: View {
    @State private var endpointRadiusM = Int(ShareRoutePrivacySettings.defaultRadius)
    @State private var hasUserEdited = false
    @State private var isHydratingInitialRadius = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonSectionLabel(localizedAppText("setup.share_privacy"))

                HorizonFlatRow(title: localizedAppText("setup.share_privacy.radius")) {
                    EmptyView()
                } trailing: {
                    Picker(
                        localizedAppText("setup.share_privacy.radius"),
                        selection: Binding(
                            get: { endpointRadiusM },
                            set: { radius in
                                guard radius != endpointRadiusM else { return }
                                hasUserEdited = true
                                endpointRadiusM = radius
                                guard !isHydratingInitialRadius else { return }
                                Task {
                                    try? await ShareRoutePrivacySettings.saveDurableRadius(UInt32(clamping: radius))
                                }
                            }
                        )
                    ) {
                        ForEach(ShareRoutePrivacySettings.radii, id: \.self) { radius in
                            Text(ShareRoutePrivacySettings.formattedRadius(radius)).tag(Int(radius))
                        }
                    }
                    .labelsHidden()
                    .tint(RideHorizonTheme.peach)
                    .accessibilityLabel(localizedAppText("setup.share_privacy.radius"))
                    .accessibilityIdentifier("setup.share-privacy.radius")
                }

                HorizonInfoBox(localizedAppText("setup.share_privacy.explanation"))
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .horizonScreenCanvas()
        .navigationTitle(localizedAppText("setup.share_privacy"))
        .task {
            let radius = Int(
                (try? await ShareRoutePrivacySettings.loadDurableRadius()) ?? ShareRoutePrivacySettings.defaultRadius)
            guard !hasUserEdited else { return }
            isHydratingInitialRadius = true
            endpointRadiusM = radius
            isHydratingInitialRadius = false
        }
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}

enum ShareRoutePrivacySettings {
    static let radiusKey = "ride.share.endpoint-radius-m"
    static var radii: [UInt32] { mobileShareRouteRadiiM() }
    static var defaultRadius: UInt32 { mobileShareRoutePreference(radiusM: nil) }
    static func validRadius(_ radiusM: UInt32) -> UInt32 {
        mobileShareRoutePreference(radiusM: radiusM)
    }

    @MainActor
    static func loadDurableRadius() async throws -> UInt32 {
        let database = try await RustPersistenceStore.open()
        let defaults = UserDefaults.standard
        if let legacyRadius = defaults.object(forKey: radiusKey) as? Int {
            let authoritative = try database.importLegacyShareRoutePrivacyRadiusM(
                radiusM: UInt32(clamping: legacyRadius))
            defaults.removeObject(forKey: radiusKey)
            return authoritative
        }
        return try database.shareRoutePrivacyRadiusM()
    }

    @MainActor
    static func saveDurableRadius(_ radiusM: UInt32) async throws {
        let database = try await RustPersistenceStore.open()
        _ = try database.saveShareRoutePrivacyRadiusM(radiusM: radiusM)
    }

    static func coversRide(
        _ points: [MobileRideMapRouteDisplayPoint],
        endpointMetadata: MobileRideMapRouteEndpointMetadata
    ) -> Bool {
        mobileShareRouteCoversRide(
            coverage: MobileShareRouteCoverageDto(
                sourcePointCount: endpointMetadata.sourcePointCount,
                candidatePointCount: endpointMetadata.candidatePointCount,
                canonicalStartVisible: endpointMetadata.canonicalStartVisible,
                canonicalEndVisible: endpointMetadata.canonicalEndVisible,
                firstSequence: points.first?.sequence,
                canonicalStartSequence: endpointMetadata.canonicalStartSequence,
                lastSequence: points.last?.sequence,
                canonicalEndSequence: endpointMetadata.canonicalEndSequence
            )
        )
    }

    static func project(
        _ points: [MobileRideMapRouteDisplayPoint],
        radiusM: UInt32
    ) -> MobileSharedRideRouteDto {
        mobileSharedRideRoute(
            points: points.map {
                MobileShareRoutePointDto(
                    latitudeDegrees: $0.latitudeDegrees,
                    longitudeDegrees: $0.longitudeDegrees,
                    connectedToPrevious: $0.connectedToPrevious
                )
            },
            radiusM: radiusM,
            zones: []
        )
    }

    static func cursorIsRetained(
        _ cursor: MobileRideDetailCursorDto?,
        by index: MobileShareRouteCursorIndex?
    ) -> Bool {
        guard let cursor, let index else { return false }
        return index.containsCursor(
            latitudeE7: cursor.latitudeE7,
            longitudeE7: cursor.longitudeE7,
            inGap: cursor.inGap
        )
    }

    static func formattedRadius(_ radiusM: UInt32) -> String {
        if radiusM >= 1_000 {
            return "\(radiusM / 1_000) km"
        }
        return "\(radiusM) m"
    }
}
