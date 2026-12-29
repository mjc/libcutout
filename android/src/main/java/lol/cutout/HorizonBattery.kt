package lol.cutout

import uniffi.cutout_mobile_ffi.MobileHorizonBatteryReadingDto
import uniffi.cutout_mobile_ffi.MobileHorizonBatterySampleDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.mobileResolveHorizonBattery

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
