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
    val validUntilElapsedMs: Long = 0L,
    val speedDisplayText: String? = null,
    val speedDisplayUnit: String? = null,
    val distanceDisplayText: String? = null,
    val distanceDisplayUnit: String? = null,
    val marginSeverity: String = SEVERITY_UNAVAILABLE,
    val showsWarningRing: Boolean = false,
    val batteryEstimated: Boolean = false,
) {
    fun speedText() = speedDisplayText ?: "--"
    fun speedUnit() = if (speedDisplayText == null) "" else speedDisplayUnit.orEmpty()
    fun remainingLifetimeMs(
        nowEpochMs: Long = 0L,
        nowElapsedMs: Long = SystemClock.elapsedRealtime(),
    ): Long {
        if (!connected || stale || receivedAtElapsedMs <= 0L) return 0L
        if (validUntilElapsedMs > 0L) {
            val elapsed = nowElapsedMs - receivedAtElapsedMs
            if (elapsed !in 0L until MAX_AGE_MS) return 0L
            return minOf(validUntilElapsedMs - nowElapsedMs, MAX_AGE_MS - elapsed).coerceAtLeast(0L)
        }
        val nowWallMs = nowEpochMs.takeIf { it != 0L } ?: System.currentTimeMillis()
        val wallAge = nowWallMs - publishedAtEpochMs
        val elapsed = nowElapsedMs - receivedAtElapsedMs
        if (wallAge !in 0L until MAX_AGE_MS || elapsed !in 0L until MAX_AGE_MS) return 0L
        return minOf(validUntilEpochMs - nowWallMs, MAX_AGE_MS - wallAge, MAX_AGE_MS - elapsed)
            .coerceAtLeast(0L)
    }

    companion object {
        private const val PREFS = "wear_ride"
        fun read(context: Context): WearRideState {
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val publishedAt = p.getLong("publishedAtEpochMs", 0L)
            val validUntil = p.getLong("validUntilEpochMs", publishedAt + MAX_AGE_MS)
            val receivedAt = p.getLong("receivedAtElapsedMs", 0L)
            val storedDeadline = p.getLong("validUntilElapsedMs", 0L)
            val wallNow = System.currentTimeMillis()
            val remainingFromWall = remainingFromWallMs(wallNow, publishedAt, validUntil)
            return WearRideState(
                connected = p.getBoolean("connected", false),
                stale = p.getBoolean("stale", true),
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
                receivedAtElapsedMs = receivedAt,
                // Preferences survive reboot; an elapsed deadline alone cannot validate that history.
                validUntilElapsedMs = (SystemClock.elapsedRealtime() + remainingFromWall).let { wallDeadline ->
                    if (storedDeadline > 0L) minOf(storedDeadline, wallDeadline) else wallDeadline
                },
                speedDisplayText = p.getString("speedDisplayText", null),
                speedDisplayUnit = p.getString("speedDisplayUnit", null),
                distanceDisplayText = p.getString("distanceDisplayText", null),
                distanceDisplayUnit = p.getString("distanceDisplayUnit", null),
                marginSeverity = p.getString("marginSeverity", SEVERITY_UNAVAILABLE) ?: SEVERITY_UNAVAILABLE,
                showsWarningRing = p.getBoolean("showsWarningRing", false),
                batteryEstimated = p.getBoolean("batteryEstimated", false),
            )
        }

        fun write(context: Context, data: DataMap) {
            val preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val hasObservation = data.getBoolean("connected", false) && !data.getBoolean("stale", true) &&
                (data.getBoolean("hasSpeed", false) || data.getBoolean("hasBattery", false) ||
                    data.getBoolean("hasPwm", false) || data.getBoolean("hasHeadroom", false))
            val wallNow = System.currentTimeMillis()
            val publishedAt = data.getLong("publishedAtEpochMs", 0L)
            val validUntil = data.getLong("validUntilEpochMs", 0L)
            val remainingFromWall = if (hasObservation) remainingFromWallMs(wallNow, publishedAt, validUntil) else 0L
            val receivedAtElapsed = SystemClock.elapsedRealtime()
            preferences.edit().apply {
                putBoolean("connected", data.getBoolean("connected", false))
                putBoolean("stale", data.getBoolean("stale", true))
                putLong("receivedAtElapsedMs", receivedAtElapsed)
                putLong("validUntilElapsedMs", receivedAtElapsed + remainingFromWall)
                // A disconnected/empty frame supersedes the preceding ride, including Tile history.
                if (!hasObservation) {
                    listOf("publishedAtEpochMs", "validUntilEpochMs", "hasSpeed", "speedMmPerSecond",
                        "hasBattery", "batteryPercent", "batteryEstimated", "hasPwm", "dutyPermille", "hasHeadroom",
                        "headroomPermille", "speedDisplayText", "speedDisplayUnit",
                        "distanceDisplayText", "distanceDisplayUnit", "marginSeverity",
                        "showsWarningRing").forEach { remove(it) }
                } else {
                    putLong("publishedAtEpochMs", data.getLong("publishedAtEpochMs", 0L))
                    putLong("validUntilEpochMs", data.getLong("validUntilEpochMs", 0L))
                    putBoolean("hasSpeed", data.getBoolean("hasSpeed", false))
                    putInt("speedMmPerSecond", data.getInt("speedMmPerSecond", Int.MIN_VALUE))
                    putBoolean("hasBattery", data.getBoolean("hasBattery", false))
                    putInt("batteryPercent", data.getInt("batteryPercent", Int.MIN_VALUE))
                    putBoolean("batteryEstimated", data.getBoolean("batteryEstimated", false))
                    putBoolean("hasPwm", data.getBoolean("hasPwm", false))
                    putInt("dutyPermille", data.getInt("dutyPermille", Int.MIN_VALUE))
                    putBoolean("hasHeadroom", data.getBoolean("hasHeadroom", false))
                    putInt("headroomPermille", data.getInt("headroomPermille", Int.MIN_VALUE))
                    data.getString("speedDisplayText")?.let { putString("speedDisplayText", it) }
                        ?: remove("speedDisplayText")
                    data.getString("speedDisplayUnit")?.let { putString("speedDisplayUnit", it) }
                        ?: remove("speedDisplayUnit")
                    data.getString("distanceDisplayText")?.let { putString("distanceDisplayText", it) }
                        ?: remove("distanceDisplayText")
                    data.getString("distanceDisplayUnit")?.let { putString("distanceDisplayUnit", it) }
                        ?: remove("distanceDisplayUnit")
                    putString("marginSeverity", data.getString("marginSeverity", SEVERITY_UNAVAILABLE))
                    putBoolean("showsWarningRing", data.getBoolean("showsWarningRing", false))
                }
            }.apply()
        }

        private fun remainingFromWallMs(
            wallNow: Long,
            publishedAt: Long,
            validUntil: Long,
        ): Long {
            if (publishedAt <= 0L) return 0L
            val wallAge = wallNow - publishedAt
            if (wallAge < -MAX_CLOCK_SKEW_MS || wallAge >= MAX_AGE_MS) return 0L
            val effectiveWallAge = wallAge.coerceAtLeast(0L)
            val effectiveNow = publishedAt + effectiveWallAge
            return minOf(validUntil - effectiveNow, MAX_AGE_MS - effectiveWallAge).coerceAtLeast(0L)
        }

        private const val MAX_AGE_MS = 2_000L
        private const val MAX_CLOCK_SKEW_MS = 10_000L
        private const val SEVERITY_UNAVAILABLE = "UNAVAILABLE"
    }
}
