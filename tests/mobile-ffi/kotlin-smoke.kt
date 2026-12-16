import java.nio.file.Files
import lol.cutout.smoke.checkCaptureHistoryBoundary
import lol.cutout.smoke.checkControllerGeometryBoundary
import lol.cutout.smoke.checkSessionAndCameraBoundary
import lol.cutout.smoke.checkEucCaptureReplay
import lol.cutout.smoke.checkNativeGattQueue
import lol.cutout.smoke.checkProductionSessionReplay
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyStatusDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyTrackerHandle

private fun checkRollingEfficiency() {
    MobileRideEfficiencyTrackerHandle().use { tracker ->
        fun sample(second: Int, power: Long, capacity: UInt?) {
            val at = second.toULong() * 1_000uL
            tracker.recordSample(at, power, 10_000u, 50u, capacity, at)
        }

        for (second in 0..30) sample(second, 720_000, null)
        val unknownPack = tracker.projection(30_000uL, false)
        check(unknownPack.status == MobileRideEfficiencyStatusDto.READY)
        check(unknownPack.whPerKmTenths == 200u && unknownPack.whPerMileTenths == 322u)
        check(unknownPack.estimatedRangeMeters == null)

        sample(31, 720_000, 900u)
        check(tracker.projection(31_000uL, false).estimatedRangeMeters == 22_500u)
        tracker.pause()
        check(tracker.projection(32_000uL, false).status == MobileRideEfficiencyStatusDto.UNAVAILABLE)
        for (second in 33..64) sample(second, -720_000, 900u)
        val balanced = tracker.projection(64_000uL, false)
        check(balanced.whPerKmTenths == 0u && balanced.estimatedRangeMeters == null)
        sample(65, -720_000, 900u)
        val recovery = tracker.projection(65_000uL, false)
        check(recovery.status == MobileRideEfficiencyStatusDto.RECOVERING)
        check(recovery.estimatedRangeMeters == null)
        tracker.reset()
        sample(0, 720_000, 900u)
        check(tracker.projection(0uL, false).status == MobileRideEfficiencyStatusDto.LEARNING)
    }
}

fun main() {
    val storage = Files.createTempDirectory("cutout-kotlin-smoke-").toFile()
    try {
        checkRollingEfficiency()
        println("PASS rolling efficiency, capacity, pause and recovery")
        checkSessionAndCameraBoundary(storage)
        println("PASS session and camera boundary")
        checkCaptureHistoryBoundary(storage)
        println("PASS persistence reopen and typed failures")
        checkControllerGeometryBoundary(storage)
        println("PASS controller geometry isolation, typed targets and reopen")
        checkEucCaptureReplay()
        println("PASS EUC capture replay and connection replacement")
        checkNativeGattQueue()
        println("PASS production GATT queue, write limits and receipts")
        checkProductionSessionReplay()
        println("PASS production session adapter and stale callbacks")
    } finally {
        check(storage.deleteRecursively())
    }
}
