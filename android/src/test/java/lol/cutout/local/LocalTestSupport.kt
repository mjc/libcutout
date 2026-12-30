package lol.cutout.local

import android.app.Activity
import android.app.AlertDialog
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import lol.cutout.RideDashboardView
import lol.cutout.RideMapRuntime
import lol.cutout.ffitest.awaitResult
import lol.cutout.ffitest.awaitValue
import lol.cutout.ffitest.findViewByTag
import lol.cutout.ffitest.layoutAtSize
import org.robolectric.Robolectric
import org.robolectric.Shadows
import uniffi.cutout_mobile_ffi.MobileRideEventDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto

internal fun elapsedNowMs(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

internal fun <T> awaitMainResult(
    timeoutSeconds: Long = 15,
    message: String = "Async database callback timed out",
    start: ((Result<T>) -> Unit) -> Unit,
): Result<T> = awaitResult(timeoutSeconds, message, ::awaitWithMainLooper, start)

internal fun <T> awaitMain(
    timeoutSeconds: Long = 15,
    message: String = "Async database callback timed out",
    start: ((Result<T>) -> Unit) -> Unit,
): T = awaitValue(timeoutSeconds, message, ::awaitWithMainLooper, start)

internal fun cleanupRide(runtime: RideMapRuntime) {
    val current = try {
        awaitMain<MobileRideMapCoreSnapshotDto?> { done ->
            runtime.withCore({ it.currentSnapshot(elapsedNowMs()) }, done)
        }
    } catch (_: Exception) {
        null
    } ?: return
    if (current.state == MobileRideLifecycleStateDto.ACTIVE || current.state == MobileRideLifecycleStateDto.PAUSED) {
        try {
            awaitMain<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
        } catch (_: Exception) {
            // Best-effort cleanup.
        }
    }
    val afterStop = try {
        awaitMain<MobileRideMapCoreSnapshotDto?> { done ->
            runtime.withCore({ it.currentSnapshot(elapsedNowMs()) }, done)
        }
    } catch (_: Exception) {
        null
    }
    if (afterStop != null && MobileRideEventDto.DISCARD in afterStop.allowedActions) {
        try {
            awaitMain<MobileRideMapCoreSnapshotDto> { done -> runtime.discard(done) }
        } catch (_: Exception) {
            // Best-effort cleanup.
        }
    }
}

internal fun findInDialog(dialog: AlertDialog?, tag: String): View {
    val root = requireNotNull(dialog?.window?.decorView) { "Dialog is not showing" }
    return requireNotNull(findViewByTag(root, tag)) { "Missing view tagged $tag" }
}

internal fun layoutRide(ride: RideDashboardView, width: Int = 1080, height: Int = 2200) {
    layoutAtSize(ride, width, height)
}

internal fun withRide(block: (Activity, RideDashboardView) -> Unit) {
    val controller = Robolectric.buildActivity(Activity::class.java).setup()
    val activity = controller.get()
    val ride = RideDashboardView(activity, {}, {})
    try {
        activity.setContentView(ride)
        controller.visible()
        block(activity, ride)
    } finally {
        (ride.parent as? ViewGroup)?.removeView(ride)
        Shadows.shadowOf(Looper.getMainLooper()).idle()
        controller.pause().stop().destroy()
    }
}
