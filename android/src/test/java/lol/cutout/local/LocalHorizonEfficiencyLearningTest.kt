package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import lol.cutout.BlePresentation
import lol.cutout.R
import lol.cutout.RideDashboardView
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileChargeModeDto
import uniffi.cutout_mobile_ffi.MobileChargeModeReadingDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyStatusDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyTrackerHandle
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading

// A replay can end while parked. Learning requires measured motion, even in RIDING state.
internal fun efficiencySpeed(mmPerSecond: Int = 5_000) = SpeedReading(
    Speed(mmPerSecond),
    MobileValueSourceDto.REPORTED,
    MobileValueQualityDto.KNOWN,
    MobileVerificationStatusDto.HARDWARE_VERIFIED,
)

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonEfficiencyLearningTest {
    @Test
    fun learningShowsUnavailableEfficiencyAndLearningRangeWithAccessibleLabels() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val ride = RideDashboardView(activity, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
            val moving = eBikeLearningPresentation(nowMs)
            ride.render(moving.copy(telemetry = checkNotNull(moving.telemetry).copy(speed = efficiencySpeed(0))))
            layoutRide(ride)
            assertEquals(
                activity.getString(R.string.ride_efficiency_unavailable),
                tagged<TextView>(ride, "ride.horizon.metric.range").text.toString(),
            )
            org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofSeconds(1))
            val movingAt = SystemClock.elapsedRealtime().toULong()
            ride.render(eBikeLearningPresentation(movingAt))
            layoutRide(ride)

            val tracker = privateField<MobileRideEfficiencyTrackerHandle?>(ride, "efficiencyTracker")
            assertEquals(MobileRideEfficiencyStatusDto.LEARNING, tracker?.projection(movingAt, false)?.status)

            val efficiencyLabel = tagged<TextView>(ride, "ride.horizon.metric.efficiency.label")
            val efficiencyValue = tagged<TextView>(ride, "ride.horizon.metric.efficiency")
            val rangeLabel = tagged<TextView>(ride, "ride.horizon.metric.range.label")
            val rangeValue = tagged<TextView>(ride, "ride.horizon.metric.range")

            assertEquals(activity.getString(R.string.ride_horizon_efficiency), efficiencyLabel.text.toString())
            assertEquals(activity.getString(R.string.ride_efficiency_unavailable), efficiencyValue.text.toString())
            assertEquals(activity.getString(R.string.ride_horizon_estimated_range), rangeLabel.text.toString())
            assertEquals(activity.getString(R.string.ride_efficiency_learning), rangeValue.text.toString())
            assertTrue(efficiencyLabel.importantForAccessibility != View.IMPORTANT_FOR_ACCESSIBILITY_NO)
            assertTrue(efficiencyValue.importantForAccessibility != View.IMPORTANT_FOR_ACCESSIBILITY_NO)
            assertTrue(rangeLabel.importantForAccessibility != View.IMPORTANT_FOR_ACCESSIBILITY_NO)
            assertTrue(rangeValue.importantForAccessibility != View.IMPORTANT_FOR_ACCESSIBILITY_NO)
        } finally {
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
            controller.pause().stop().destroy()
        }
    }

    private fun eBikeLearningPresentation(nowMs: ULong): BlePresentation {
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val connectionToken = MobileConnectionAttemptTokenDto(
            generation = 1UL,
            platformIdentifier = "ui-replay",
        )
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.EBIKE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            speed = efficiencySpeed(),
            speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            operatingState = RideOperatingState.RIDING,
            chargeMode = MobileChargeModeReadingDto(
                MobileChargeModeDto.NOT_CHARGING,
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryLevelReported = BatteryLevelReading(
                BatteryLevel(81u.toUByte()),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            batteryLevelEstimated = null,
            batteryLevelEstimatedObservedAtMs = null,
            packCapacityWh = 900u,
            voltage = null,
            voltageObservedAtMs = null,
            batteryCurrent = BatteryCurrentReading(
                BatteryCurrent.CurrentOut(100u),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(nowMs),
            power = PowerReading(
                Power(720_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            powerObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        return base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(
                    generation = connectionToken.generation,
                    token = connectionToken,
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    transport = MobileConnectionTransportStateDto.CONNECTED,
                ),
                identity = identity,
            )),
            telemetry = telemetry,
        )
    }

    private fun layoutRide(ride: RideDashboardView) {
        ride.measure(
            View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(2200, View.MeasureSpec.EXACTLY),
        )
        ride.layout(0, 0, 1080, 2200)
    }

    private fun <T : View> tagged(root: View, tag: String): T {
        if (root.tag == tag) {
            @Suppress("UNCHECKED_CAST")
            return root as T
        }
        if (root is ViewGroup) {
            for (index in 0 until root.childCount) {
                findTagged<T>(root.getChildAt(index), tag)?.let { return it }
            }
        }
        throw AssertionError("No view tagged $tag")
    }

    private fun <T : View> findTagged(root: View, tag: String): T? {
        if (root.tag == tag) {
            @Suppress("UNCHECKED_CAST")
            return root as T
        }
        if (root is ViewGroup) {
            for (index in 0 until root.childCount) {
                findTagged<T>(root.getChildAt(index), tag)?.let { return it }
            }
        }
        return null
    }

    @Suppress("UNCHECKED_CAST")
    private fun <T> privateField(target: Any, name: String): T =
        target.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(target) as T
}
