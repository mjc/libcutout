package lol.cutout

import android.content.Context
import java.util.Locale
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.rideCurrentDisplay

/** Shared labels for Rust-normalized telemetry, without reconstructing protocol semantics. */
internal object TelemetryValueFormatting {
    fun current(context: Context, value: BatteryCurrent): String {
        fun amount(milliamps: UInt) = rideCurrentDisplay(milliamps.coerceAtMost(Int.MAX_VALUE.toUInt()).toInt()).text
        return when (value) {
            BatteryCurrent.Zero -> "${amount(0u)} A"
            is BatteryCurrent.CurrentIn -> context.getString(R.string.pack_current_in, amount(value.milliamps))
            is BatteryCurrent.CurrentOut -> context.getString(R.string.pack_current_out, amount(value.milliamps))
            is BatteryCurrent.Unknown -> "${amount(value.milliamps)} A ?"
        }
    }

    fun footpad(ui: CutoutUi, value: MobileFootpadTelemetryDto): String = when (value.contactState) {
        MobileFootpadContactState.NONE -> ui.label("footpad.contact.none")
        MobileFootpadContactState.LEFT -> ui.label("footpad.contact.left")
        MobileFootpadContactState.RIGHT -> ui.label("footpad.contact.right")
        MobileFootpadContactState.BOTH -> ui.label("footpad.contact.both")
        null -> String.format(Locale.getDefault(), ui.label("footpad.state").replace("%lld", "%d"), value.state.toInt())
    }
}
