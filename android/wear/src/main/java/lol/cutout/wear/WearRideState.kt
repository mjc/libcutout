package lol.cutout.wear

import android.content.Context
import android.os.SystemClock
import android.provider.Settings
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
    val maxAgeMs: Long = 0L,
    val maxClockSkewMs: Long = -1L,
) {
    fun speedText() = speedDisplayText ?: "--"
    fun speedUnit() = if (speedDisplayText == null) "" else speedDisplayUnit.orEmpty()
    fun remainingLifetimeMs(
        nowEpochMs: Long = 0L,
        nowElapsedMs: Long = SystemClock.elapsedRealtime(),
    ): Long {
        if (!connected || stale || receivedAtElapsedMs <= 0L || nowElapsedMs <= 0L) return 0L
        if (maxAgeMs <= 0L || maxClockSkewMs < 0L) return 0L
        if (publishedAtEpochMs <= 0L || validUntilEpochMs <= 0L) return 0L
        val frameLifetime = checkedSubtract(validUntilEpochMs, publishedAtEpochMs) ?: return 0L
        if (frameLifetime <= 0L || frameLifetime > maxAgeMs) return 0L
        val elapsed = checkedSubtract(nowElapsedMs, receivedAtElapsedMs) ?: return 0L
        if (elapsed !in 0L until maxAgeMs) return 0L
        val monotonicAgeCap = checkedSubtract(maxAgeMs, elapsed) ?: return 0L
        val monotonicCap = minOf(frameLifetime, monotonicAgeCap)
        if (validUntilElapsedMs < 0L) return 0L
        if (validUntilElapsedMs > 0L) {
            val untilElapsedDeadline = checkedSubtract(validUntilElapsedMs, nowElapsedMs) ?: return 0L
            return minOf(untilElapsedDeadline, monotonicCap).coerceAtLeast(0L)
        }
        val nowWallMs = nowEpochMs.takeIf { it != 0L } ?: System.currentTimeMillis()
        val wallAge = checkedSubtract(nowWallMs, publishedAtEpochMs) ?: return 0L
        if (wallAge !in 0L until maxAgeMs) return 0L
        val untilWallDeadline = checkedSubtract(validUntilEpochMs, nowWallMs) ?: return 0L
        val wallAgeCap = checkedSubtract(maxAgeMs, wallAge) ?: return 0L
        return minOf(untilWallDeadline, wallAgeCap, monotonicCap).coerceAtLeast(0L)
    }

    companion object {
        private const val PREFS = "wear_ride"
        private const val SEVERITY_UNAVAILABLE = "UNAVAILABLE"
        private const val KEY_PUBLISHED_AT = "publishedAtEpochMs"
        private const val KEY_VALID_UNTIL = "validUntilEpochMs"
        private const val KEY_MAX_AGE_MS = "maxAgeMs"
        private const val KEY_MAX_CLOCK_SKEW_MS = "maxClockSkewMs"
        private const val KEY_RECEIVED_AT_ELAPSED = "receivedAtElapsedMs"
        private const val KEY_VALID_UNTIL_ELAPSED = "validUntilElapsedMs"
        private const val KEY_BOOT_COUNT = "bootCount"

        private val OBSERVATION_KEYS = listOf(
            KEY_PUBLISHED_AT,
            KEY_VALID_UNTIL,
            KEY_MAX_AGE_MS,
            KEY_MAX_CLOCK_SKEW_MS,
            KEY_BOOT_COUNT,
            "hasSpeed",
            "speedMmPerSecond",
            "hasBattery",
            "batteryPercent",
            "batteryEstimated",
            "hasPwm",
            "dutyPermille",
            "hasHeadroom",
            "headroomPermille",
            "speedDisplayText",
            "speedDisplayUnit",
            "distanceDisplayText",
            "distanceDisplayUnit",
            "marginSeverity",
            "showsWarningRing",
        )

        fun read(context: Context): WearRideState {
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val storedConnected = p.getBoolean("connected", false)
            val storedStale = p.getBoolean("stale", true)
            val hasRequiredTimingKeys = p.contains(KEY_PUBLISHED_AT) &&
                p.contains(KEY_VALID_UNTIL) &&
                p.contains(KEY_MAX_AGE_MS) &&
                p.contains(KEY_MAX_CLOCK_SKEW_MS)
            val publishedAt = p.getLong(KEY_PUBLISHED_AT, 0L)
            val validUntil = p.getLong(KEY_VALID_UNTIL, 0L)
            val maxAgeMs = p.getLong(KEY_MAX_AGE_MS, 0L)
            val maxClockSkewMs = p.getLong(KEY_MAX_CLOCK_SKEW_MS, -1L)
            val receivedAt = p.getLong(KEY_RECEIVED_AT_ELAPSED, 0L)
            val storedDeadline = p.getLong(KEY_VALID_UNTIL_ELAPSED, 0L)
            val storedBootCount = p.getInt(KEY_BOOT_COUNT, -1)
            val wallNow = System.currentTimeMillis()
            val nowElapsed = SystemClock.elapsedRealtime()
            val effectiveDeadline = if (storedConnected && !storedStale && hasRequiredTimingKeys) {
                resolvePersistedDeadlineElapsedMs(
                    wallNow = wallNow,
                    nowElapsedMs = nowElapsed,
                    publishedAtEpochMs = publishedAt,
                    validUntilEpochMs = validUntil,
                    maxAgeMs = maxAgeMs,
                    maxClockSkewMs = maxClockSkewMs,
                    receivedAtElapsedMs = receivedAt,
                    storedDeadlineElapsedMs = storedDeadline,
                    storedBootCount = storedBootCount,
                    currentBootCount = currentBootCount(context),
                )
            } else {
                0L
            }
            return WearRideState(
                connected = storedConnected,
                stale = storedStale || effectiveDeadline <= 0L,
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
                validUntilElapsedMs = effectiveDeadline,
                speedDisplayText = p.getString("speedDisplayText", null),
                speedDisplayUnit = p.getString("speedDisplayUnit", null),
                distanceDisplayText = p.getString("distanceDisplayText", null),
                distanceDisplayUnit = p.getString("distanceDisplayUnit", null),
                marginSeverity = p.getString("marginSeverity", SEVERITY_UNAVAILABLE) ?: SEVERITY_UNAVAILABLE,
                showsWarningRing = p.getBoolean("showsWarningRing", false),
                batteryEstimated = p.getBoolean("batteryEstimated", false),
                maxAgeMs = maxAgeMs,
                maxClockSkewMs = maxClockSkewMs,
            )
        }

        fun write(context: Context, data: DataMap) {
            val preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val connected = data.getBoolean("connected", false)
            val incomingStale = data.getBoolean("stale", true)
            val hasValue = data.getBoolean("hasSpeed", false) ||
                data.getBoolean("hasBattery", false) ||
                data.getBoolean("hasPwm", false) ||
                data.getBoolean("hasHeadroom", false)
            val hasRequiredTimingKeys = data.containsKey(KEY_PUBLISHED_AT) &&
                data.containsKey(KEY_VALID_UNTIL) &&
                data.containsKey(KEY_MAX_AGE_MS) &&
                data.containsKey(KEY_MAX_CLOCK_SKEW_MS)
            val publishedAt = data.getLong(KEY_PUBLISHED_AT, 0L)
            val validUntil = data.getLong(KEY_VALID_UNTIL, 0L)
            val maxAgeMs = data.getLong(KEY_MAX_AGE_MS, 0L)
            val maxClockSkewMs = data.getLong(KEY_MAX_CLOCK_SKEW_MS, -1L)
            val wallNow = System.currentTimeMillis()
            val receivedAtElapsed = SystemClock.elapsedRealtime()
            val validUntilElapsed = resolveWriteDeadlineElapsedMs(
                connected = connected,
                stale = incomingStale,
                hasValue = hasValue,
                hasRequiredTimingKeys = hasRequiredTimingKeys,
                wallNow = wallNow,
                receivedAtElapsedMs = receivedAtElapsed,
                publishedAtEpochMs = publishedAt,
                validUntilEpochMs = validUntil,
                maxAgeMs = maxAgeMs,
                maxClockSkewMs = maxClockSkewMs,
            )
            val hasObservation = validUntilElapsed > 0L
            val bootCount = if (hasObservation) currentBootCount(context) else -1
            preferences.edit().apply {
                putBoolean("connected", connected)
                putBoolean("stale", !hasObservation)
                putLong(KEY_RECEIVED_AT_ELAPSED, receivedAtElapsed)
                putLong(KEY_VALID_UNTIL_ELAPSED, validUntilElapsed)
                // A disconnected, stale, malformed, or empty frame supersedes the preceding ride.
                if (!hasObservation) {
                    OBSERVATION_KEYS.forEach { remove(it) }
                } else {
                    putLong(KEY_PUBLISHED_AT, publishedAt)
                    putLong(KEY_VALID_UNTIL, validUntil)
                    putLong(KEY_MAX_AGE_MS, maxAgeMs)
                    putLong(KEY_MAX_CLOCK_SKEW_MS, maxClockSkewMs)
                    if (bootCount >= 0) putInt(KEY_BOOT_COUNT, bootCount) else remove(KEY_BOOT_COUNT)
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

        internal fun resolveWriteDeadlineElapsedMs(
            connected: Boolean,
            stale: Boolean,
            hasValue: Boolean,
            hasRequiredTimingKeys: Boolean,
            wallNow: Long,
            receivedAtElapsedMs: Long,
            publishedAtEpochMs: Long,
            validUntilEpochMs: Long,
            maxAgeMs: Long,
            maxClockSkewMs: Long,
        ): Long {
            if (!connected || stale || !hasValue || !hasRequiredTimingKeys || receivedAtElapsedMs <= 0L) {
                return 0L
            }
            val remaining = remainingFromWallMs(
                wallNow = wallNow,
                publishedAt = publishedAtEpochMs,
                validUntil = validUntilEpochMs,
                maxAgeMs = maxAgeMs,
                maxClockSkewMs = maxClockSkewMs,
            )
            if (remaining <= 0L) return 0L
            return checkedAdd(receivedAtElapsedMs, remaining) ?: 0L
        }

        internal fun resolvePersistedDeadlineElapsedMs(
            wallNow: Long,
            nowElapsedMs: Long,
            publishedAtEpochMs: Long,
            validUntilEpochMs: Long,
            maxAgeMs: Long,
            maxClockSkewMs: Long,
            receivedAtElapsedMs: Long,
            storedDeadlineElapsedMs: Long,
            storedBootCount: Int,
            currentBootCount: Int,
        ): Long {
            if (nowElapsedMs <= 0L || receivedAtElapsedMs <= 0L || storedDeadlineElapsedMs <= 0L) {
                return 0L
            }
            if (storedBootCount >= 0 && currentBootCount >= 0 && storedBootCount != currentBootCount) {
                return 0L
            }
            val elapsed = checkedSubtract(nowElapsedMs, receivedAtElapsedMs) ?: return 0L
            if (elapsed !in 0L until maxAgeMs) return 0L
            // Preferences survive reboot: bound by wall clock as well, and never extend past
            // the originally stored monotonic deadline or the Rust-provided frame lifetime.
            val remainingFromWall = remainingFromWallMs(
                wallNow = wallNow,
                publishedAt = publishedAtEpochMs,
                validUntil = validUntilEpochMs,
                maxAgeMs = maxAgeMs,
                maxClockSkewMs = maxClockSkewMs,
            )
            if (remainingFromWall <= 0L) return 0L
            val frameLifetime = checkedSubtract(validUntilEpochMs, publishedAtEpochMs) ?: return 0L
            val wallDeadline = checkedAdd(nowElapsedMs, remainingFromWall) ?: return 0L
            val lifetimeDeadline = checkedAdd(receivedAtElapsedMs, minOf(frameLifetime, maxAgeMs)) ?: return 0L
            val deadline = minOf(storedDeadlineElapsedMs, wallDeadline, lifetimeDeadline)
            return if (deadline > nowElapsedMs) deadline else 0L
        }

        internal fun remainingFromWallMs(
            wallNow: Long,
            publishedAt: Long,
            validUntil: Long,
            maxAgeMs: Long,
            maxClockSkewMs: Long,
        ): Long {
            if (publishedAt <= 0L || validUntil <= 0L || maxAgeMs <= 0L || maxClockSkewMs < 0L) {
                return 0L
            }
            val frameLifetime = checkedSubtract(validUntil, publishedAt) ?: return 0L
            if (frameLifetime <= 0L || frameLifetime > maxAgeMs) return 0L
            val wallAge = checkedSubtract(wallNow, publishedAt) ?: return 0L
            // Reject readings too far ahead (beyond Rust clock-skew allowance) or at/past Rust max age.
            if (wallAge < -maxClockSkewMs || wallAge >= maxAgeMs) return 0L
            val effectiveWallAge = wallAge.coerceAtLeast(0L)
            val effectiveNow = checkedAdd(publishedAt, effectiveWallAge) ?: return 0L
            val untilDeadline = checkedSubtract(validUntil, effectiveNow) ?: return 0L
            val ageRemaining = checkedSubtract(maxAgeMs, effectiveWallAge) ?: return 0L
            return minOf(untilDeadline, ageRemaining).coerceAtLeast(0L)
        }

        private fun currentBootCount(context: Context): Int =
            Settings.Global.getInt(context.contentResolver, Settings.Global.BOOT_COUNT, -1)

        private fun checkedSubtract(a: Long, b: Long): Long? {
            val result = a - b
            return if (((a xor b) and (a xor result)) < 0L) null else result
        }

        private fun checkedAdd(a: Long, b: Long): Long? {
            val result = a + b
            return if (((a xor result) and (b xor result)) < 0L) null else result
        }
    }
}
