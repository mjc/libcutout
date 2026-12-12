package lol.cutout.wear

import android.content.Context
import android.os.SystemClock
import com.google.android.gms.wearable.DataMap

data class WearRideState(
    val connected: Boolean,
    val stale: Boolean,
    val speedMmPerSecond: Int?,
    val batteryPercent: Int?,
    val dutyPermille: Int?,
    val headroomPermille: Int?,
) {
    fun speedText() = speedMmPerSecond?.let { "%.1f".format(it / 1000.0 * 2.236936) } ?: "--"
    fun fresh(): Boolean = !stale && connected

    companion object {
        private const val PREFS = "wear_ride"
        fun read(context: Context): WearRideState {
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val updated = p.getLong("receivedAtElapsedMs", 0)
            val monotonicAge = SystemClock.elapsedRealtime() - updated
            val wallAge = System.currentTimeMillis() - p.getLong("publishedAtEpochMs", 0L)
            val agedOut = updated == 0L || monotonicAge !in 0L..3_000L || wallAge !in 0L..3_000L
            return WearRideState(
                connected = p.getBoolean("connected", false),
                stale = p.getBoolean("stale", true) || agedOut,
                speedMmPerSecond = p.getInt("speedMmPerSecond", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasSpeed", false) && !agedOut
                },
                batteryPercent = p.getInt("batteryPercent", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasBattery", false) && !agedOut
                },
                dutyPermille = p.getInt("dutyPermille", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasPwm", false) && !agedOut
                },
                headroomPermille = p.getInt("headroomPermille", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasHeadroom", false) && !agedOut
                },
            )
        }

        fun write(context: Context, data: DataMap) {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().apply {
                putBoolean("connected", data.getBoolean("connected", false))
                putBoolean("stale", data.getBoolean("stale", true))
                putLong("updatedAtElapsedMs", data.getLong("updatedAtElapsedMs", 0L))
                putLong("receivedAtElapsedMs", SystemClock.elapsedRealtime())
                putLong("publishedAtEpochMs", data.getLong("publishedAtEpochMs", 0L))
                putBoolean("hasSpeed", data.getBoolean("hasSpeed", false))
                putInt("speedMmPerSecond", data.getInt("speedMmPerSecond", Int.MIN_VALUE))
                putBoolean("hasBattery", data.getBoolean("hasBattery", false))
                putInt("batteryPercent", data.getInt("batteryPercent", Int.MIN_VALUE))
                putBoolean("hasPwm", data.getBoolean("hasPwm", false))
                putInt("dutyPermille", data.getInt("dutyPermille", Int.MIN_VALUE))
                putBoolean("hasHeadroom", data.getBoolean("hasHeadroom", false))
                putInt("headroomPermille", data.getInt("headroomPermille", Int.MIN_VALUE))
            }.apply()
        }
    }
}
