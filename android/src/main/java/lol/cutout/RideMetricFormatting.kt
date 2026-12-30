package lol.cutout

import android.content.Context
import uniffi.cutout_mobile_ffi.MobileRideDisplayUnitDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.rideDistanceDisplay
import uniffi.cutout_mobile_ffi.rideDistanceDisplayForUnits
import uniffi.cutout_mobile_ffi.rideDurationText
import uniffi.cutout_mobile_ffi.ridePowerDisplay
import uniffi.cutout_mobile_ffi.rideSpeedDisplay
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits
import kotlin.math.pow
import kotlin.math.roundToLong

/** Presentation of canonical Rust totals shared by Live, history, and notifications. */
internal object RideMetricFormatting {
    @Deprecated("Pass useMetricUnits explicitly via rideDistance(context, millimetres, useMetricUnits).")
    fun distance(context: Context, meters: Double): String {
        val millimetres = when {
            meters.isNaN() || meters.isInfinite() -> 0L
            else -> (meters * 1_000.0).roundToLong()
        }
        val quantity = rideDistanceDisplay(millimetres)
        return "${quantity.text} ${unitWord(context, quantity.unit)}"
    }

    fun rideDistance(context: Context, millimetres: Long, useMetricUnits: Boolean): String {
        val quantity = rideDistanceDisplayForUnits(millimetres, useMetricUnits)
        return "${quantity.text} ${unitWord(context, quantity.unit)}"
    }

    fun rideDistance(context: Context, millimetres: ULong, useMetricUnits: Boolean): String =
        rideDistance(context, millimetres.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(), useMetricUnits)

    fun estimatedRange(context: Context, metres: UInt, useMetricUnits: Boolean): String {
        val quantity = rideDistanceDisplayForUnits(metres.toLong() * 1_000L, useMetricUnits)
        val wholeUnits = (quantity.scaled / 10.0.pow(quantity.fractionDigits.toInt())).roundToLong()
        return "$wholeUnits ${unitWord(context, quantity.unit)}"
    }

    fun duration(milliseconds: ULong): String = rideDurationText(milliseconds)

    fun elapsed(elapsed: MobileRideElapsedTimeDto, unavailable: String = "—"): String = when (elapsed) {
        is MobileRideElapsedTimeDto.Complete -> duration(elapsed.durationMilliseconds)
        is MobileRideElapsedTimeDto.Partial -> "≥ ${duration(elapsed.durationMilliseconds)}"
        MobileRideElapsedTimeDto.Unavailable -> unavailable
    }

    @Deprecated("Pass useMetricUnits explicitly via rideSpeed(millimetresPerSecond, useMetricUnits).")
    fun speed(millimetresPerSecond: Long): String = rideSpeedDisplay(millimetresPerSecond).text

    @Deprecated("Pass useMetricUnits explicitly via rideSpeedUnit(context, useMetricUnits).")
    fun speedUnit(context: Context): String = unitWord(context, rideSpeedDisplay(0).unit)

    fun rideSpeed(millimetresPerSecond: Long, useMetricUnits: Boolean): String =
        rideSpeedDisplayForUnits(millimetresPerSecond, useMetricUnits).text

    fun rideSpeedUnit(context: Context, useMetricUnits: Boolean): String =
        unitWord(context, rideSpeedDisplayForUnits(0, useMetricUnits).unit)

    fun power(context: Context, milliwatts: Long): String {
        val quantity = ridePowerDisplay(milliwatts)
        return "${quantity.text} ${unitWord(context, quantity.unit)}"
    }

    private fun unitWord(context: Context, unit: MobileRideDisplayUnitDto): String = when (unit) {
        MobileRideDisplayUnitDto.MILES_PER_HOUR -> context.getString(R.string.speed_unit)
        MobileRideDisplayUnitDto.MILES -> context.getString(R.string.distance_unit)
        MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR -> context.getString(R.string.speed_unit_metric)
        MobileRideDisplayUnitDto.KILOMETRES -> context.getString(R.string.distance_unit_metric)
        MobileRideDisplayUnitDto.KILOWATTS -> "kW"
        MobileRideDisplayUnitDto.PERCENT -> "%"
    }
}
