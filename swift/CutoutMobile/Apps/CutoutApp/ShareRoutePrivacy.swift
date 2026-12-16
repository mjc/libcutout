import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct ShareRoutePrivacySettingsView: View {
    @AppStorage(ShareRoutePrivacySettings.radiusKey) private var endpointRadiusM = 200

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonSectionLabel(localizedAppText("setup.share_privacy"))

                HorizonFlatRow(title: localizedAppText("setup.share_privacy.radius")) {
                    EmptyView()
                } trailing: {
                    Picker(localizedAppText("setup.share_privacy.radius"), selection: $endpointRadiusM) {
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
        .onAppear {
            guard let storedRadius = UInt32(exactly: endpointRadiusM),
                ShareRoutePrivacySettings.radii.contains(storedRadius)
            else {
                endpointRadiusM = Int(ShareRoutePrivacySettings.defaultRadius)
                return
            }
        }
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}

enum ShareRoutePrivacySettings {
    static let radiusKey = "ride.share.endpoint-radius-m"
    static var radii: [UInt32] { mobileShareRouteRadiiM() }
    static var defaultRadius: UInt32 { radii.first ?? 200 }
    static func validRadius(_ radiusM: UInt32) -> UInt32 {
        radii.contains(radiusM) ? radiusM : defaultRadius
    }

    static func coversRide(
        _ points: [MobileRideMapRouteDisplayPoint],
        endpointMetadata: MobileRideMapRouteEndpointMetadata
    ) -> Bool {
        guard endpointMetadata.sourcePointCount > 0,
            endpointMetadata.candidatePointCount == endpointMetadata.sourcePointCount,
            endpointMetadata.canonicalStartVisible,
            endpointMetadata.canonicalEndVisible,
            let startSequence = endpointMetadata.canonicalStartSequence,
            let endSequence = endpointMetadata.canonicalEndSequence,
            points.first?.sequence == startSequence,
            points.last?.sequence == endSequence
        else { return false }
        return true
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
        by points: [MobileShareRoutePointDto]
    ) -> Bool {
        guard let cursor, !cursor.inGap,
            let latitudeE7 = cursor.latitudeE7,
            let longitudeE7 = cursor.longitudeE7
        else { return false }
        return points.contains { point in
            Int64((point.latitudeDegrees * 10_000_000).rounded()) == Int64(latitudeE7)
                && Int64((point.longitudeDegrees * 10_000_000).rounded()) == Int64(longitudeE7)
        }
    }

    static func formattedRadius(_ radiusM: UInt32) -> String {
        if radiusM >= 1_000 {
            return "\(radiusM / 1_000) km"
        }
        return "\(radiusM) m"
    }
}
