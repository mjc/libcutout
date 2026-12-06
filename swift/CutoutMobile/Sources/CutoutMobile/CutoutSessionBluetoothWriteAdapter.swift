import CoreBluetooth
import Foundation

/// Owns native write back-pressure and receipt ordering for one BLE connection boundary.
final class CutoutSessionBluetoothWriteAdapter {
    private let pendingWrites = CoreBluetoothWriteQueue(capacity: 64)
    private var nextWriteID: UInt64 = 0
    private let makeCaptureReceipt:
        (
            BluetoothUuid,
            Data,
            UInt64
        ) -> (CoreBluetoothWriteDisposition) -> Bool
    private let recordWrite: (BluetoothUuid, Data) -> Void
    private let recordWriteWithResponse: (BluetoothUuid, Data) -> Void

    init(
        makeCaptureReceipt:
            @escaping (
                BluetoothUuid,
                Data,
                UInt64
            ) -> (CoreBluetoothWriteDisposition) -> Bool,
        recordWrite: @escaping (BluetoothUuid, Data) -> Void,
        recordWriteWithResponse: @escaping (BluetoothUuid, Data) -> Void = { _, _ in }
    ) {
        self.makeCaptureReceipt = makeCaptureReceipt
        self.recordWrite = recordWrite
        self.recordWriteWithResponse = recordWriteWithResponse
    }

    func submit(
        channel: BluetoothUuid,
        bytes: Data,
        writeType: CBCharacteristicWriteType = .withoutResponse,
        priority: CoreBluetoothWritePriority = .ordinary,
        peripheral: CBPeripheral,
        characteristic: CBCharacteristic,
        isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        if writeType == .withResponse {
            guard isCurrent() else {
                onReceipt(.cancelled)
                return .cancelled
            }
            peripheral.writeValue(bytes, for: characteristic, type: .withResponse)
            recordWriteWithResponse(channel, bytes)
            onReceipt(.submitted)
            return .submitted
        }
        return submit(
            channel: channel,
            bytes: bytes,
            priority: priority,
            canSend: { peripheral.canSendWriteWithoutResponse },
            isCurrent: isCurrent,
            write: { peripheral.writeValue(bytes, for: characteristic, type: .withoutResponse) },
            onReceipt: onReceipt
        )
    }

    func submit(
        channel: BluetoothUuid,
        bytes: Data,
        priority: CoreBluetoothWritePriority = .ordinary,
        canSend: @escaping () -> Bool,
        isCurrent: @escaping () -> Bool,
        write: @escaping () -> Void,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        let (writeID, overflow) = nextWriteID.addingReportingOverflow(1)
        guard !overflow else {
            onReceipt(.rejected)
            return .rejected
        }
        nextWriteID = writeID

        let captureReceipt = makeCaptureReceipt(channel, bytes, writeID)
        guard captureReceipt(.queued) else {
            onReceipt(.rejected)
            return .rejected
        }
        return pendingWrites.submit(
            canSend: {
                isCurrent() && canSend()
            },
            priority: priority,
            isCurrent: {
                isCurrent()
            },
            write: { [recordWrite] in
                write()
                recordWrite(channel, bytes)
            },
            onReceipt: { disposition in
                if disposition != .queued {
                    _ = captureReceipt(disposition)
                }
                onReceipt(disposition)
            }
        )
    }

    func flush(peripheral: CBPeripheral, isCurrent: @escaping () -> Bool) {
        pendingWrites.flush {
            isCurrent() && peripheral.canSendWriteWithoutResponse
        }
    }

    func clear() {
        pendingWrites.clear()
    }
}
