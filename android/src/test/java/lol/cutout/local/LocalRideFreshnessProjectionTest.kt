package lol.cutout.local

import android.app.Activity
import android.graphics.drawable.GradientDrawable
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import java.time.Duration
import lol.cutout.CutoutUi
import lol.cutout.DemoModeController
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.HorizonPowerFlowView
import lol.cutout.HorizonTokens
import lol.cutout.R
import lol.cutout.RideDashboardView
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonWarningSeverityDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRiderPowerSourceDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.mobileProjectHorizonPowerFlow

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideFreshnessProjectionTest {
    @Test
    fun explicitDemoDropoutReprojectsFreshFootpadAsUnavailableForAccessibility() = withRide { activity, ride ->
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD)
            demo.pauseTicker()
            demo.stepTo(10_000uL)
            val connected = checkNotNull(demo.currentState())
            ride.renderDemo(connected)
            layoutRide(ride)

            val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
            val activeRidge = checkNotNull(
                privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"),
            )
            assertTrue(activeRidge.leftContact)
            assertTrue(activeRidge.rightContact)
            assertTrue(activeRidge.leftGlowPermille > 0.toUShort())
            assertTrue(activeRidge.rightGlowPermille > 0.toUShort())
            val activeAccessibility = checkNotNull(
                privateField<View?>(ride, "horizonBackdropAccessibilityHost")?.contentDescription?.toString(),
            )

            // Keep the packet's channel timestamps fresh while marking an explicit link dropout.
            ride.renderDemo(connected.copy(inDropout = true))
            layoutRide(ride)

            val lostRidge = checkNotNull(
                privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"),
            )
            assertEquals(MobileHorizonFootpadRidgeModeDto.UNAVAILABLE, lostRidge.mode)
            assertEquals(MobileHorizonFootpadContactSummaryDto.UNAVAILABLE, lostRidge.contactSummary)
            assertFalse(lostRidge.leftContact)
            assertFalse(lostRidge.rightContact)
            assertEquals(0.toUShort(), lostRidge.leftGlowPermille)
            assertEquals(0.toUShort(), lostRidge.rightGlowPermille)
            val lostAccessibility = privateField<View?>(ride, "horizonBackdropAccessibilityHost")
                ?.contentDescription?.toString()
            assertNotEquals(activeAccessibility, lostAccessibility)
            assertTrue(
                lostAccessibility.orEmpty().contains(activity.getString(R.string.ride_footpad_contact_unavailable)),
            )
            assertFalse(lostAccessibility.orEmpty().contains(CutoutUi(activity).label("footpad.contact.both")))
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun footpadDetailsRemainFreshAfterUnrelatedAggregateExpiry() = withRide { activity, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(5))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(3_000L).toULong()
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val freshAt = MobileMonotonicMillisDto(nowMs)
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs - 2_001UL),
            speed = SpeedReading(
                Speed(8_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.SOURCE_VERIFIED,
            ),
            speedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            operatingState = RideOperatingState.RIDING,
            power = PowerReading(
                Power(720_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            powerObservedAtMs = freshAt,
            batteryCurrent = BatteryCurrentReading(
                BatteryCurrent.CurrentOut(100u),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = freshAt,
            voltage = VoltageReading(
                Voltage(72_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = freshAt,
            footpad = MobileFootpadTelemetryDto(
                state = 3u,
                contactState = MobileFootpadContactState.BOTH,
                adc1Milliunits = 3_100,
                adc2Milliunits = 3_000,
                adc1ScaleMaxMilliunits = 3_300u.toUShort(),
                adc2ScaleMaxMilliunits = 3_300u.toUShort(),
            ),
            footpadContactObservedAtMs = freshAt,
            footpadAdc1ObservedAtMs = freshAt,
            footpadAdc2ObservedAtMs = freshAt,
        )
        ride.render(
            base.copy(
                session = session.copy(
                    connection = session.connection.copy(
                        readiness = MobileConnectionReadinessDto.VERIFIED,
                        transport = MobileConnectionTransportStateDto.CONNECTED,
                    ),
                    identity = identity,
                ),
                telemetry = telemetry,
            ),
        )
        layoutRide(ride)

        val footpad = ride.currentDetailsSnapshot().single {
            it.label == CutoutUi(activity).label("footpad.title")
        }
        assertEquals(CutoutUi(activity).label("footpad.contact.both"), footpad.value)
        val ridge = checkNotNull(
            privateField<MobileHorizonFootpadRidgeDto?>(
                checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable")),
                "footpadRidge",
            ),
        )
        assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, ridge.mode)
        assertTrue(ridge.leftContact)
        assertTrue(ridge.rightContact)
    }

    @Test
    fun aggregateExpiryHidesRenderedPowerButIndependentPowerProjectionStaysFresh() = withRide { _, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(5))
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(3_000L).toULong()
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.SCOOTER,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            vescApplicationQuery = null,
        )
        val freshAt = MobileMonotonicMillisDto(nowMs)
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs - 2_001UL),
            speed = SpeedReading(
                Speed(8_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.SOURCE_VERIFIED,
            ),
            speedObservedAtMs = freshAt,
            operatingState = RideOperatingState.RIDING,
            power = PowerReading(
                Power(720_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            powerObservedAtMs = freshAt,
            batteryCurrent = BatteryCurrentReading(
                BatteryCurrent.CurrentOut(100u),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = freshAt,
            voltage = VoltageReading(
                Voltage(72_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = freshAt,
        )
        val rustProjection = mobileProjectHorizonPowerFlow(
            MobileHorizonPowerFlowInputDto(
                powerMilliwatts = 720_000,
                powerSource = MobileRiderPowerSourceDto.REPORTED,
                powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
                powerObservedAtMs = nowMs,
                batteryCurrent = BatteryCurrent.CurrentOut(100u),
                batteryCurrentObservedAtMs = nowMs,
                voltageObservedAtMs = nowMs,
                operatingState = RideOperatingState.RIDING,
                speedMmPerS = 8_000u,
                speedObservedAtMs = nowMs,
                nowMs = nowMs,
            ),
        )
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, rustProjection.powerFreshness)
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, rustProjection.currentFreshness)
        assertEquals(MobileHorizonPowerFlowStateDto.DRAW, rustProjection.state)

        fun renderTelemetry(snapshot: uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto) {
            ride.render(
                base.copy(
                    session = session.copy(
                        connection = session.connection.copy(
                            readiness = MobileConnectionReadinessDto.VERIFIED,
                            transport = MobileConnectionTransportStateDto.CONNECTED,
                        ),
                        identity = identity,
                    ),
                    telemetry = snapshot,
                ),
            )
            layoutRide(ride)
        }

        renderTelemetry(telemetry)
        val staleAggregateView = checkNotNull(privateField<HorizonPowerFlowView?>(ride, "horizonPowerFlowView"))
        assertNull(
            privateField<uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto?>(staleAggregateView, "projection"),
        )
        val staleAggregateDescription = staleAggregateView.contentDescription?.toString().orEmpty()
        assertTrue(staleAggregateDescription.contains("—"))

        renderTelemetry(
            telemetry.copy(
                atMs = freshAt,
                controllerTemperature = TemperatureReading(
                    Temperature(41_000),
                    MobileValueSourceDto.REPORTED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                controllerTemperatureObservedAtMs = MobileMonotonicMillisDto(nowMs - 2_001UL),
            ),
        )
        val currentAggregateView = checkNotNull(privateField<HorizonPowerFlowView?>(ride, "horizonPowerFlowView"))
        val currentProjection = checkNotNull(
            privateField<uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto?>(currentAggregateView, "projection"),
        )
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, currentProjection.powerFreshness)
        assertEquals(MobileHorizonPowerFlowFreshnessDto.FRESH, currentProjection.currentFreshness)
        assertEquals(MobileHorizonPowerFlowStateDto.DRAW, currentProjection.state)
        val currentDescription = currentAggregateView.contentDescription?.toString().orEmpty()
        assertFalse(currentDescription.contains("—"))
        assertTrue(currentDescription.contains(" W"))
        assertNotEquals(staleAggregateDescription, currentDescription)
    }

    @Test
    fun demoContextShowsFreshReportedTemperatureAndAssist() = withRide { activity, ride ->
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE)
            demo.pauseTicker()
            val euc = checkNotNull(demo.currentState())
            val eucTelemetry = checkNotNull(euc.presentation.telemetry)
            val temperature = checkNotNull(eucTelemetry.controllerTemperature)
            assertEquals(MobileValueSourceDto.REPORTED, temperature.source)
            assertEquals(MobileValueQualityDto.KNOWN, temperature.quality)
            assertNotNull(eucTelemetry.controllerTemperatureObservedAtMs)
            ride.renderDemo(euc)
            layoutRide(ride)
            val context = tagged<TextView>(ride, "ride.hero.context")
            assertEquals(View.VISIBLE, context.visibility)
            assertTrue(context.text.toString().startsWith("Controller "))

            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_BIKE)
            demo.pauseTicker()
            val ebike = checkNotNull(demo.currentState())
            val ebikeTelemetry = checkNotNull(ebike.presentation.telemetry)
            val assist = checkNotNull(ebikeTelemetry.ebikeAssistLevel)
            assertEquals(MobileValueSourceDto.REPORTED, assist.source)
            assertEquals(MobileValueQualityDto.KNOWN, assist.quality)
            assertNotNull(ebikeTelemetry.ebikeAssistLevelObservedAtMs)
            ride.renderDemo(ebike)
            layoutRide(ride)
            val ebikeContext = tagged<TextView>(ride, "ride.hero.context")
            assertEquals(View.VISIBLE, ebikeContext.visibility)
            assertEquals(
                activity.getString(R.string.ride_horizon_ebike_assist_level, assist.value.value.toInt()),
                ebikeContext.text.toString(),
            )
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun activeRideWarningUsesRustCautionAndCriticalSeverityColors() = withRide { _, ride ->
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
        )
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong()
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            vescWarning = MobileVescRideWarningDto.DUTY_PUSHBACK,
            rideWarningSeverity = MobileHorizonWarningSeverityDto.CAUTION,
        )
        val presentation = base.copy(
            session = session.copy(
                connection = session.connection.copy(
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    transport = MobileConnectionTransportStateDto.CONNECTED,
                ),
                identity = identity,
            ),
            telemetry = telemetry,
        )

        ride.render(presentation)
        layoutRide(ride)
        val banner = tagged<View>(ride, "ride.cockpit.warning")
        assertEquals(View.VISIBLE, banner.visibility)
        assertEquals(HorizonTokens.AMBER, (banner.background as GradientDrawable).color?.defaultColor)

        ride.render(
            presentation.copy(
                telemetry = telemetry.copy(
                    vescWarning = MobileVescRideWarningDto.MOSFET_TEMPERATURE,
                    rideWarningSeverity = MobileHorizonWarningSeverityDto.CRITICAL,
                ),
            ),
        )
        layoutRide(ride)
        assertEquals(View.VISIBLE, banner.visibility)
        assertEquals(HorizonTokens.CORAL, (banner.background as GradientDrawable).color?.defaultColor)
    }

    @Test
    fun demoRangeLearningExpiresOnFakeDeviceClock() = withRide { activity, ride ->
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_BIKE)
            demo.pauseTicker()
            val initial = checkNotNull(demo.currentState())
            val initialTelemetry = checkNotNull(initial.presentation.telemetry)
            assertNotNull(initialTelemetry.batteryLevelReported)
            assertNotNull(initialTelemetry.batteryLevelReportedObservedAtMs)
            val baseline = initial.copy(
                presentation = initial.presentation.copy(
                    telemetry = initialTelemetry.copy(packCapacityWh = 900u),
                ),
            )
            ride.renderDemo(baseline)
            demo.stepTo(1_000uL)
            val latest = checkNotNull(demo.currentState())
            val learning = latest.copy(
                presentation = latest.presentation.copy(
                    telemetry = checkNotNull(latest.presentation.telemetry).copy(packCapacityWh = 900u),
                ),
            )
            ride.renderDemo(learning)
            ride.applyDisplayPreferences(ride.currentDisplayPreferences().copy(showEstimatedRange = true))
            layoutRide(ride)
            val range = tagged<TextView>(ride, "ride.horizon.metric.range")
            assertEquals(activity.getString(R.string.ride_efficiency_learning), range.text.toString())

            ride.renderDemo(learning.copy(monotonicNowMs = learning.monotonicNowMs + 2_001UL))
            layoutRide(ride)
            assertEquals(activity.getString(R.string.ride_efficiency_unavailable), range.text.toString())
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
        }
    }

    private fun withRide(block: (Activity, RideDashboardView) -> Unit) {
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
