package lol.cutout.local

import android.os.Looper
import org.robolectric.Shadows.shadowOf
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Drains callbacks posted to Robolectric's paused main looper during bounded async waits. */
internal fun awaitWithMainLooper(
    latch: CountDownLatch,
    timeout: Long,
    unit: TimeUnit,
): Boolean {
    val deadline = System.nanoTime() + unit.toNanos(timeout)
    val mainLooper = shadowOf(Looper.getMainLooper())
    // A callback posted to the paused looper cannot signal the latch until the next idle().
    // Check promptly for fast database operations, then back off for slower work.
    var pollMillis = 1L
    while (latch.count > 0 && System.nanoTime() < deadline) {
        mainLooper.idle()
        if (latch.count > 0) {
            val remaining = deadline - System.nanoTime()
            if (remaining > 0) {
                latch.await(minOf(TimeUnit.MILLISECONDS.toNanos(pollMillis), remaining), TimeUnit.NANOSECONDS)
                pollMillis = minOf(pollMillis * 2, 10L)
            }
        }
    }
    mainLooper.idle()
    return latch.count == 0L
}
