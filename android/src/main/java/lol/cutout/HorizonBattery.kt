package lol.cutout

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileHorizonBatteryReadingDto
import uniffi.cutout_mobile_ffi.MobileHorizonBatterySampleDto
import uniffi.cutout_mobile_ffi.MobilePackBatteryDisplayDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.mobileResolveHorizonBattery
import uniffi.cutout_mobile_ffi.mobileResolvePackBattery

internal fun horizonMonotonicNowMs(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

internal fun MobileTelemetrySnapshotDto.horizonBatteryReportedInput(): MobileHorizonBatteryReadingDto? =
    batteryLevelReported?.let { reading ->
        MobileHorizonBatteryReadingDto(
            percent = reading.value.value,
            observedAtMs = batteryLevelReportedObservedAtMs?.milliseconds,
        )
    }

internal fun MobileTelemetrySnapshotDto.horizonBatteryEstimatedInput(): MobileHorizonBatteryReadingDto? =
    batteryLevelEstimated?.let { reading ->
        MobileHorizonBatteryReadingDto(
            percent = reading.value.value,
            observedAtMs = batteryLevelEstimatedObservedAtMs?.milliseconds,
        )
    }

/** Resolves the fresh reported or estimated battery sample through Rust, preserving source and clock. */
internal fun MobileTelemetrySnapshotDto.horizonBattery(nowMs: ULong): MobileHorizonBatterySampleDto? =
    mobileResolveHorizonBattery(
        reported = horizonBatteryReportedInput(),
        estimated = horizonBatteryEstimatedInput(),
        nowMs = nowMs,
    )

/** Resolves the Pack/Tune battery projection directly through Rust. */
internal fun resolvePackBattery(
    bms: MobileBmsSnapshotDto?,
    telemetry: MobileTelemetrySnapshotDto?,
    nowMs: ULong,
): MobilePackBatteryDisplayDto? =
    mobileResolvePackBattery(
        bmsPercent = bms?.energyPercent?.value?.value,
        bmsEstimated = bms?.energyPercent?.source == MobileValueSourceDto.ESTIMATED,
        reported = telemetry?.horizonBatteryReportedInput(),
        estimated = telemetry?.horizonBatteryEstimatedInput(),
        nowMs = nowMs,
    )

internal fun MobilePackBatteryDisplayDto.displayText(): String =
    (if (isEstimated) "≈" else "") + "$percent%"

/** Schedules a single main-thread redraw at Rust's returned `refreshAtMs` deadline. */
internal class PackBatteryRefreshScheduler(
    private val isAttached: () -> Boolean,
    private val nowMs: () -> ULong = ::horizonMonotonicNowMs,
    private val onRefresh: (ULong) -> Unit,
) {
    private val handler = Handler(Looper.getMainLooper())
    private val refreshRunnable = Runnable { onRefresh(nowMs()) }
    private var nextRefreshAtMs: ULong? = null

    fun schedule(refreshAtMs: ULong?, currentNowMs: ULong) {
        cancel()
        nextRefreshAtMs = refreshAtMs
        if (!isAttached() || refreshAtMs == null) return
        val delayMs = if (refreshAtMs > currentNowMs) {
            (refreshAtMs - currentNowMs).coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
        } else {
            1L
        }
        handler.postDelayed(refreshRunnable, delayMs)
    }

    fun cancel() {
        handler.removeCallbacks(refreshRunnable)
    }

    fun clear() {
        nextRefreshAtMs = null
        cancel()
    }

    fun onAttached() {
        if (nextRefreshAtMs == null) return
        onRefresh(nowMs())
    }
}
