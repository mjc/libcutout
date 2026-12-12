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
    val publishedAtEpochMs: Long,
    val validUntilEpochMs: Long,
    val receivedAtElapsedMs: Long,
) {
    val speedMph: Double? get() = speedMmPerSecond?.let { it / 1000.0 * 2.236936 }

    fun speedText() = speedMph?.let { "%.1f".format(it) } ?: "--"
    fun fresh(): Boolean = !stale && connected
    fun remainingLifetimeMs(): Long {
        val wallRemaining = validUntilEpochMs - System.currentTimeMillis()
        val monotonicRemaining = receivedAtElapsedMs + MAX_AGE_MS - SystemClock.elapsedRealtime()
        return minOf(wallRemaining, monotonicRemaining).coerceIn(0L, MAX_AGE_MS)
    }

    companion object {
        private const val PREFS = "wear_ride"
        fun read(context: Context): WearRideState {
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val updated = p.getLong("receivedAtElapsedMs", 0)
            val monotonicAge = SystemClock.elapsedRealtime() - updated
            val publishedAt = p.getLong("publishedAtEpochMs", 0L)
            val validUntil = p.getLong("validUntilEpochMs", publishedAt + MAX_AGE_MS)
            val wallAge = System.currentTimeMillis() - publishedAt
            val agedOut = updated == 0L || monotonicAge !in 0L..MAX_AGE_MS ||
                wallAge !in 0L..MAX_AGE_MS || System.currentTimeMillis() >= validUntil
            return WearRideState(
                connected = p.getBoolean("connected", false),
                stale = p.getBoolean("stale", true) || agedOut,
                speedMmPerSecond = p.getInt("speedMmPerSecond", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasSpeed", false)
                },
                batteryPercent = p.getInt("batteryPercent", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasBattery", false)
                },
                dutyPermille = p.getInt("dutyPermille", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasPwm", false)
                },
                headroomPermille = p.getInt("headroomPermille", Int.MIN_VALUE).takeIf {
                    p.getBoolean("hasHeadroom", false)
                },
                publishedAtEpochMs = publishedAt,
                validUntilEpochMs = validUntil,
                receivedAtElapsedMs = updated,
            )
        }

        fun write(context: Context, data: DataMap) {
            val preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val hasObservation = data.getBoolean("connected", false) && !data.getBoolean("stale", true) &&
                (data.getBoolean("hasSpeed", false) || data.getBoolean("hasBattery", false) ||
                    data.getBoolean("hasPwm", false) || data.getBoolean("hasHeadroom", false))
            preferences.edit().apply {
                putBoolean("connected", data.getBoolean("connected", false))
                putBoolean("stale", data.getBoolean("stale", true))
                putLong("updatedAtElapsedMs", data.getLong("updatedAtElapsedMs", 0L))
                putLong("receivedAtElapsedMs", SystemClock.elapsedRealtime())
                if (hasObservation) {
                    putLong("publishedAtEpochMs", data.getLong("publishedAtEpochMs", 0L))
                    putLong("validUntilEpochMs", data.getLong("validUntilEpochMs", 0L))
                    putBoolean("hasSpeed", data.getBoolean("hasSpeed", false))
                    putInt("speedMmPerSecond", data.getInt("speedMmPerSecond", Int.MIN_VALUE))
                    putBoolean("hasBattery", data.getBoolean("hasBattery", false))
                    putInt("batteryPercent", data.getInt("batteryPercent", Int.MIN_VALUE))
                    putBoolean("hasPwm", data.getBoolean("hasPwm", false))
                    putInt("dutyPermille", data.getInt("dutyPermille", Int.MIN_VALUE))
                    putBoolean("hasHeadroom", data.getBoolean("hasHeadroom", false))
                    putInt("headroomPermille", data.getInt("headroomPermille", Int.MIN_VALUE))
                }
            }.apply()
        }

        private const val MAX_AGE_MS = 2_000L
    }
}
