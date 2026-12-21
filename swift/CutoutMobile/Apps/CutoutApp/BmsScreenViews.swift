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
    @State private var cellMapQuery = ""
    @State private var lastSelectedGroupIndex: Int?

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
                ScrollViewReader { proxy in
                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 18) {
                            contentSection()
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 20)
                        .padding(.bottom, 32)
                    }
                    .safeAreaPadding(.bottom)
                    .onChange(of: content.kind) { oldKind, newKind in
                        if oldKind == .cellDetail, newKind == .cellMap, let target = lastSelectedGroupIndex {
                            DispatchQueue.main.async {
                                proxy.scrollTo("bms.group.\(target)", anchor: .center)
                            }
                        }
                        if newKind != .overview && newKind != .cellMap && newKind != .cellDetail {
                            showsLocalCellMap = false
                            cellMapQuery = ""
                            lastSelectedGroupIndex = nil
                        }
                    }
                    .onChange(of: selectedGroupIndex, initial: true) { _, newValue in
                        if let newValue {
                            lastSelectedGroupIndex = newValue
                        }
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
        .horizonScreenCanvas()
    }

    private func openGroupDetail(_ index: Int) {
        lastSelectedGroupIndex = index
        showGroupDetail(index)
    }

    @ViewBuilder
    private func contentSection() -> some View {
        switch content.kind {
        case .overview:
            if showsLocalCellMap && exploreCellMap == nil {
                BmsCellMapLayout(
                    snapshot: content.snapshot,
                    query: $cellMapQuery,
                    selectedGroupIndex: lastSelectedGroupIndex,
                    showGroupDetail: openGroupDetail,
                    showOverview: { showsLocalCellMap = false }
                )
            } else {
                BmsPackLayout(
                    snapshot: content.snapshot,
                    rideState: rideState,
                    showGroupDetail: openGroupDetail,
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
                query: $cellMapQuery,
                selectedGroupIndex: lastSelectedGroupIndex,
                showGroupDetail: openGroupDetail,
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
                showGroupDetail: openGroupDetail,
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
