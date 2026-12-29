import CutoutMobileFFI

extension SessionConnectionPhase {
    public var linkDiagnostic: MobileLinkDiagnosticDto? {
        switch self {
        case .bluetoothUnavailable(let raw): .unavailable(raw: Int32(clamping: raw))
        case .connecting(let model): .connecting(model: model.dto)
        case .failed(let failure): failure.linkDiagnostic
        default: nil
        }
    }
}

extension SessionConnectionFailure {
    public var linkDiagnostic: MobileLinkDiagnosticDto {
        switch self {
        case .missingNotifyChannel: .missingNotifyChannel
        case .missingWriteChannel: .missingWriteChannel
        case .sessionFailed(let message): .sessionFailed(message: message)
        case .connectFailed(let message): .connectFailed(message: message)
        case .serviceDiscoveryFailed(let message): .serviceDiscoveryFailed(message: message)
        case .characteristicDiscoveryFailed(let message): .characteristicDiscoveryFailed(message: message)
        case .notificationFailed(let message): .notificationFailed(message: message)
        case .notificationIngestFailed(let message): .notificationIngestFailed(message: message)
        case .identificationFailed(.timedOut): .timedOut
        case .identificationFailed(.malformedResponse): .malformedResponse
        case .identificationFailed(.conflictingEvidence): .conflictingEvidence
        case .identificationFailed(.unsupported): .unsupported
        }
    }
}

extension MobileLinkDiagnosticDto {
    public var failure: SessionConnectionFailure? {
        switch self {
        case .missingNotifyChannel: .missingNotifyChannel
        case .missingWriteChannel: .missingWriteChannel
        case .sessionFailed(let message): .sessionFailed(message)
        case .connectFailed(let message): .connectFailed(message)
        case .serviceDiscoveryFailed(let message): .serviceDiscoveryFailed(message)
        case .characteristicDiscoveryFailed(let message): .characteristicDiscoveryFailed(message)
        case .notificationFailed(let message): .notificationFailed(message)
        case .notificationIngestFailed(let message): .notificationIngestFailed(message)
        case .timedOut: .identificationFailed(.timedOut)
        case .malformedResponse: .identificationFailed(.malformedResponse)
        case .conflictingEvidence: .identificationFailed(.conflictingEvidence)
        case .unsupported: .identificationFailed(.unsupported)
        case .connecting, .unavailable: nil
        }
    }
}

extension SessionConnectionPhase {
    func linkStage(recordOnly: Bool = false) -> MobileLinkStageDto {
        switch self {
        case .starting: .starting
        case .scanning: .scanning
        case .bluetoothPermissionDenied: .permissionDenied
        case .bluetoothUnavailable: .unavailable
        case .connecting: .connecting
        case .discoveringServices: .discovering
        case .subscribing: .subscribing
        case .live: recordOnly ? .capturing : .live
        case .failed: .failed
        }
    }
}

extension SessionConnectionPresentation {
    public var linkEvent: MobileLinkEventDto {
        let stage = phase.linkStage(recordOnly: isRecordOnly)
        return .progress(connection: connection, stage: stage)
    }

}

extension SessionConnectionPhase {
    public static func fromLink(_ view: MobileLinkViewDto) -> SessionConnectionPhase {
        switch view.stage {
        case .starting, .identified: return .starting
        case .scanning: return .scanning
        case .permissionDenied: return .bluetoothPermissionDenied
        case .unavailable:
            if case .unavailable(let raw) = view.diagnostic { return .bluetoothUnavailable(rawState: Int(raw)) }
            return .bluetoothUnavailable(rawState: 0)
        case .connecting:
            if case .connecting(let model) = view.diagnostic { return .connecting(model: ElectricUnicycleModel(model)) }
            return .discoveringServices
        case .discovering, .retrying: return .discoveringServices
        case .subscribing: return .subscribing
        case .live, .capturing: return .live
        case .failed: return .failed(view.diagnostic?.failure ?? .identificationFailed(.timedOut))
        }
    }
}
