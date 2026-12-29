package lol.cutout

import android.os.SystemClock
import uniffi.cutout_mobile_ffi.MobileChargeEstimateStateDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimator
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto

/** Android presentation adapter for the Rust-owned charge estimator. */
class ChargeEstimateRuntime(
    private val estimator: MobileChargeEstimator = MobileChargeEstimator(),
) : AutoCloseable {
    private var closed = false

    /** Forward snapshots and the platform clock; Rust owns admission and estimator lifetime. */
    @Synchronized
    fun observe(
        session: MobileDeviceSessionSnapshotDto?,
        settings: MobileSettingsDto?,
        telemetry: MobileTelemetrySnapshotDto?,
    ): MobileChargeEstimateStateDto? {
        check(!closed) { "Charge estimate runtime is closed" }
        return estimator.observeSession(
            session?.connection,
            settings?.connection?.token,
            settings?.defaultChargeProfile,
            telemetry,
            MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong()),
        )
    }

    @Synchronized
    override fun close() {
        if (closed) return
        closed = true
        estimator.close()
    }
}
