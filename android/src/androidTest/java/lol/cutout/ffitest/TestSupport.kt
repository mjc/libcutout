package lol.cutout.ffitest

import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import android.widget.FrameLayout
import android.widget.TextView
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import lol.cutout.RideMapSurface
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading

fun <T> awaitResult(
    timeoutSeconds: Long = 15,
    message: String = "Async callback did not complete",
    wait: (CountDownLatch, Long, TimeUnit) -> Boolean = { latch, timeout, unit -> latch.await(timeout, unit) },
    start: ((Result<T>) -> Unit) -> Unit,
): Result<T> {
    val latch = CountDownLatch(1)
    val result = AtomicReference<Result<T>?>()
    start { value ->
        result.set(value)
        latch.countDown()
    }
    check(wait(latch, timeoutSeconds, TimeUnit.SECONDS)) { message }
    return checkNotNull(result.get())
}

fun <T> awaitValue(
    timeoutSeconds: Long = 15,
    message: String = "Async callback did not complete",
    wait: (CountDownLatch, Long, TimeUnit) -> Boolean = { latch, timeout, unit -> latch.await(timeout, unit) },
    start: ((Result<T>) -> Unit) -> Unit,
): T = awaitResult(timeoutSeconds, message, wait, start).getOrThrow()

fun testLocationSample(
    lat: Double,
    lon: Double,
    wallMs: ULong,
    altitudeMeters: Double = 12.0,
    speedMetersPerSecond: Double = 6.0,
    horizontalAccuracyMeters: Double = 4.0,
    verticalAccuracyMeters: Double = 5.0,
    speedAccuracyMetersPerSecond: Double = 0.2,
    courseDegrees: Double = 45.0,
    courseAccuracyDegrees: Double = 2.0,
) = MobilePhoneLocationSampleDto(
    wallClockUnixMs = wallMs,
    sourceTimestampUnixSeconds = null,
    latitudeDegrees = lat,
    longitudeDegrees = lon,
    altitudeMeters = altitudeMeters,
    horizontalAccuracyMeters = horizontalAccuracyMeters,
    verticalAccuracyMeters = verticalAccuracyMeters,
    speedMetersPerSecond = speedMetersPerSecond,
    speedAccuracyMetersPerSecond = speedAccuracyMetersPerSecond,
    courseDegrees = courseDegrees,
    courseAccuracyDegrees = courseAccuracyDegrees,
)

fun configuredContext(base: Context, dark: Boolean, fontScale: Float? = null): Context {
    val config = Configuration(base.resources.configuration)
    config.uiMode = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
        if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
    if (fontScale != null) config.fontScale = fontScale
    return base.createConfigurationContext(config)
}

fun layoutAtSize(view: View, widthPx: Int, heightPx: Int) {
    val w = widthPx.coerceAtLeast(1)
    val h = heightPx.coerceAtLeast(1)
    view.measure(
        View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
        View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
    )
    view.layout(0, 0, w, h)
}

fun layoutAtPhoneSize(context: Context, view: View, widthDp: Int = 393, heightDp: Int = 852) {
    val density = context.resources.displayMetrics.density
    layoutAtSize(view, (widthDp * density).toInt(), (heightDp * density).toInt())
}

fun drawViewToBitmap(view: View, width: Int = view.width, height: Int = view.height): Bitmap {
    val bitmap = Bitmap.createBitmap(width.coerceAtLeast(1), height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
    view.draw(Canvas(bitmap))
    return bitmap
}

fun countNonBackgroundPixels(bitmap: Bitmap, backgroundColor: Int, step: Int = 2): Int {
    var count = 0
    for (y in 0 until bitmap.height step step) {
        for (x in 0 until bitmap.width step step) {
            if (bitmap.getPixel(x, y) != backgroundColor) count++
        }
    }
    return count
}

fun findViewByTag(root: View, tag: String): View? = viewTree(root).firstOrNull { it.tag == tag }

inline fun <reified T : View> requireViewByTag(root: View, tag: String): T =
    findViewByTag(root, tag) as? T ?: error("Missing ${T::class.java.simpleName} tagged $tag")

fun collectViewTexts(root: View): List<String> =
    viewTree(root).mapNotNull { (it as? TextView)?.text?.toString()?.takeIf(String::isNotBlank) }.toList()

fun hasViewText(root: View, expected: String): Boolean =
    viewTree(root).any { it is TextView && it.text?.toString() == expected }

@Suppress("UNCHECKED_CAST")
fun <T> readPrivateField(target: Any, name: String): T =
    target.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(target) as T

fun reportedVoltage(
    millivolts: Int,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.HARDWARE_VERIFIED,
) = VoltageReading(Voltage(millivolts), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun reportedCurrent(
    value: BatteryCurrent,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.HARDWARE_VERIFIED,
) = BatteryCurrentReading(value, MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun reportedSpeed(
    mmPerSecond: Int,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.HARDWARE_VERIFIED,
) = SpeedReading(Speed(mmPerSecond), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun reportedPower(
    milliwatts: Long,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.HARDWARE_VERIFIED,
) = PowerReading(Power(milliwatts), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun reportedTemperature(
    celsius: Int,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.HARDWARE_VERIFIED,
) = TemperatureReading(Temperature(celsius * 1_000), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun reportedDistance(
    millimetres: ULong,
    verification: MobileVerificationStatusDto = MobileVerificationStatusDto.SOURCE_VERIFIED,
) = DistanceReading(Distance(millimetres), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, verification)

fun uuidBytes(id: String): ByteArray {
    val uuid = UUID.fromString(id)
    return ByteBuffer.allocate(16)
        .putLong(uuid.mostSignificantBits)
        .putLong(uuid.leastSignificantBits)
        .array()
}

open class FakeRideMapSurface(context: Context) : FrameLayout(context), RideMapSurface {
    override val view: View get() = this
    override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
    override var onChargingSpotSelected: ((String) -> Unit)? = null
    override fun show(projection: MobileRideMapRouteProjectionDto) = Unit
    override fun showCurrentLocation(latitude: Double, longitude: Double) = Unit
    override fun clearRoute() = Unit
    override fun currentMapCenter(): LatLng? = null
    override fun currentCameraPosition(): CameraPosition? = null
    override fun restoreCameraPosition(position: CameraPosition?) = Unit
    override fun showChargingSpots(spots: List<MobileChargingSpotDto>, selectedId: String?) = Unit
    override fun recenter() = Unit
    override fun setActive(value: Boolean) = Unit
    override fun onHostStart() = Unit
    override fun onHostResume() = Unit
    override fun onHostPause() = Unit
    override fun onHostStop() = Unit
    override fun onHostDestroy() = Unit
    override fun onHostLowMemory() = Unit
}
