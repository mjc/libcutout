import CutoutMobile
import SwiftUI

struct BmsScreenView: View {
    let screen: PevScreen
    let rideState: EucRideScreenState?
    let bmsSnapshot: BmsSnapshot?
    let selectedGroupIndex: Int?
    let showGroupDetail: (Int) -> Void
    let showCellMap: () -> Void
    var showOverview: (() -> Void)? = nil
    var exploreCellMap: (() -> Void)? = nil
    var returnToRide: (() -> Void)? = nil

    @State private var showsLocalCellMap = false

    private var content: PevBmsContent {
        screen.bmsContentOrUnavailable
    }

    var body: some View {
        Group {
            if content.kind == .noData {
                BmsNoDataLayout(
                    screen: screen,
                    content: content,
                    rideState: rideState,
                    liveSnapshot: bmsSnapshot,
                    returnToRide: returnToRide
                )
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 18) {
                        contentSection()
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 20)
                    .padding(.bottom, 32)
                }
                .safeAreaPadding(.bottom)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(PevColors.primaryText)
        .horizonScreenCanvas()
        .onChange(of: content.kind) { _, newKind in
            if newKind != .overview {
                showsLocalCellMap = false
            }
        }
    }

    @ViewBuilder
    private func contentSection() -> some View {
        switch content.kind {
        case .overview:
            if showsLocalCellMap && exploreCellMap == nil {
                BmsCellMapLayout(
                    snapshot: content.snapshot,
                    showGroupDetail: showGroupDetail,
                    showOverview: { showsLocalCellMap = false }
                )
            } else {
                BmsPackLayout(
                    snapshot: content.snapshot,
                    rideState: rideState,
                    showGroupDetail: showGroupDetail,
                    showCellMap: {
                        if let exploreCellMap {
                            exploreCellMap()
                        } else {
                            showsLocalCellMap = true
                        }
                    },
                    returnToRide: returnToRide
                )
            }
        case .cellMap:
            BmsCellMapLayout(
                snapshot: content.snapshot,
                showGroupDetail: showGroupDetail,
                showOverview: showOverview ?? {
                    showsLocalCellMap = false
                    showCellMap()
                }
            )
        case .unknownTopology:
            BmsUnknownTopologyLayout(
                snapshot: content.snapshot,
                rideState: rideState,
                returnToRide: returnToRide
            )
        case .cellDetail:
            BmsDetailLayout(
                content: content,
                selectedGroupIndex: selectedGroupIndex,
                showGroupDetail: showGroupDetail,
                showCellMap: {
                    showsLocalCellMap = true
                    showCellMap()
                }
            )
        case .noData:
            EmptyView()
        }
    }
}
