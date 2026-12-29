package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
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
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.EbikeAssistLevel
import uniffi.cutout_mobile_ffi.EbikeAssistLevelReading
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonWarningSeverityDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRiderPowerSourceDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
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
    fun portraitDemoWarningFollowsSubtitleAtNormalAndLargeTextSizes() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD)
            demo.pauseTicker()
            val state = checkNotNull(demo.currentState())
            val telemetry = checkNotNull(state.presentation.telemetry).copy(
                vescWarning = MobileVescRideWarningDto.MOSFET_TEMPERATURE,
                rideWarningSeverity = MobileHorizonWarningSeverityDto.CRITICAL,
            )
            for (fontScale in listOf(1f, 2f)) {
                val config = android.content.res.Configuration(activity.resources.configuration).apply {
                    this.fontScale = fontScale
                }
                val ride = RideDashboardView(activity.createConfigurationContext(config), {}, {})
                activity.setContentView(ride)
                ride.renderDemo(state.copy(presentation = state.presentation.copy(telemetry = telemetry)))
                ride.measure(
                    View.MeasureSpec.makeMeasureSpec(786, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(1704, View.MeasureSpec.EXACTLY),
                )
                ride.layout(0, 0, 786, 1704)
                val badge = tagged<View>(ride, "ride.cockpit.warning")
                val subtitle = tagged<View>(ride, "ride.hero.speed.state").parent as View
                val hero = tagged<ViewGroup>(ride, "ride.horizon.backdrop")
                val subtitleBounds = android.graphics.Rect(0, 0, subtitle.width, subtitle.height)
                hero.offsetDescendantRectToMyCoords(subtitle, subtitleBounds)
                assertTrue("Demo warning must be shown at font scale $fontScale", badge.isShown)
                assertTrue("Warning overlaps subtitle at font scale $fontScale", badge.top > subtitleBounds.bottom)
                assertTrue("Warning must fit within the scrolling hero", badge.bottom <= hero.height)
            }
        } finally {
            demo.close()
            host.pause().stop().destroy()
        }
    }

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
        val nowMs = systemNowMs()
        val freshAt = MobileMonotonicMillisDto(nowMs)
        val telemetry = verifiedVescTelemetry(
            nowMs = nowMs,
            atMs = nowMs - 2_001UL,
            speedObservedAtMs = nowMs,
            powerObservedAtMs = nowMs,
            batteryCurrentObservedAtMs = nowMs,
            voltageObservedAtMs = nowMs,
        ).copy(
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
            verifiedVescPresentation(
                vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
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
        val nowMs = systemNowMs()
        val freshAt = MobileMonotonicMillisDto(nowMs)
        val telemetry = verifiedVescTelemetry(
            nowMs = nowMs,
            atMs = nowMs - 2_001UL,
            speedObservedAtMs = nowMs,
            powerObservedAtMs = nowMs,
            batteryCurrentObservedAtMs = nowMs,
            voltageObservedAtMs = nowMs,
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

        fun renderTelemetry(snapshot: MobileTelemetrySnapshotDto) {
            ride.render(
                verifiedVescPresentation(
                    vehicleKind = MobileVehicleKindDto.SCOOTER,
                    vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                    telemetry = snapshot,
                ),
            )
            layoutRide(ride)
        }

        renderTelemetry(telemetry)
        val staleAggregateView = checkNotNull(privateField<HorizonPowerFlowView?>(ride, "horizonPowerFlowView"))
        assertNull(powerFlowProjection(staleAggregateView))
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
        val currentProjection = checkNotNull(powerFlowProjection(currentAggregateView))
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
    fun demoEbikesAssistContextExpiresOnDemoClockWithoutDropout() = withRide { activity, ride ->
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_BIKE)
            demo.pauseTicker()
            val ebike = checkNotNull(demo.currentState())
            val assist = checkNotNull(checkNotNull(ebike.presentation.telemetry).ebikeAssistLevel)
            ride.renderDemo(ebike)
            layoutRide(ride)

            val context = tagged<TextView>(ride, "ride.hero.context")
            assertEquals(
                activity.getString(R.string.ride_horizon_ebike_assist_level, assist.value.value.toInt()),
                context.text.toString(),
            )

            val expiredNow = ebike.monotonicNowMs + 2_001UL
            val staleAssist = ebike.copy(
                monotonicNowMs = expiredNow,
                presentation = ebike.presentation.copy(
                    telemetry = checkNotNull(ebike.presentation.telemetry).copy(
                        atMs = MobileMonotonicMillisDto(expiredNow),
                    ),
                ),
            )
            ride.renderDemo(staleAssist)
            layoutRide(ride)

            assertFalse(staleAssist.inDropout)
            val aggregateAt = checkNotNull(checkNotNull(staleAssist.presentation.telemetry).atMs).milliseconds
            val assistAt = checkNotNull(checkNotNull(staleAssist.presentation.telemetry).ebikeAssistLevelObservedAtMs).milliseconds
            assertTrue(aggregateAt <= expiredNow)
            assertTrue(expiredNow - aggregateAt <= 2_000UL)
            assertTrue(expiredNow - assistAt > 2_000UL)
            assertTrue(context.visibility != View.VISIBLE || context.text.isNullOrBlank())
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun footpadRidgeBecomesUnavailableWhenOnlyFootpadTimestampsExpire() = withRide { activity, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(5))
        val nowMs = systemNowMs()
        val freshAt = MobileMonotonicMillisDto(nowMs)
        val staleFootpadAt = MobileMonotonicMillisDto(nowMs - 2_001UL)
        val baseTelemetry = verifiedVescTelemetry(
            nowMs = nowMs,
            atMs = nowMs,
            speedObservedAtMs = nowMs,
            powerObservedAtMs = nowMs,
            batteryCurrentObservedAtMs = nowMs,
            voltageObservedAtMs = nowMs,
        ).copy(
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
            verifiedVescPresentation(
                vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                telemetry = baseTelemetry,
            ),
        )
        layoutRide(ride)
        val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
        val activeRidge = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, activeRidge.mode)
        assertTrue(
            checkNotNull(privateField<View?>(ride, "horizonBackdropAccessibilityHost")?.contentDescription?.toString())
                .contains(CutoutUi(activity).label("footpad.contact.both")),
        )

        ride.render(
            verifiedVescPresentation(
                vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                telemetry = baseTelemetry.copy(
                    atMs = freshAt,
                    speedObservedAtMs = freshAt,
                    powerObservedAtMs = freshAt,
                    batteryCurrentObservedAtMs = freshAt,
                    voltageObservedAtMs = freshAt,
                    footpadContactObservedAtMs = staleFootpadAt,
                    footpadAdc1ObservedAtMs = staleFootpadAt,
                    footpadAdc2ObservedAtMs = staleFootpadAt,
                ),
            ),
        )
        layoutRide(ride)

        val expiredRidge = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
        assertEquals(MobileHorizonFootpadRidgeModeDto.UNAVAILABLE, expiredRidge.mode)
        assertEquals(MobileHorizonFootpadContactSummaryDto.UNAVAILABLE, expiredRidge.contactSummary)
        assertFalse(expiredRidge.leftContact)
        assertFalse(expiredRidge.rightContact)
        val accessibility = privateField<View?>(ride, "horizonBackdropAccessibilityHost")?.contentDescription?.toString().orEmpty()
        assertTrue(accessibility.contains(activity.getString(R.string.ride_footpad_contact_unavailable)))
        assertFalse(accessibility.contains(CutoutUi(activity).label("footpad.contact.both")))
        val status = ride.contentDescription?.toString().orEmpty()
        assertNotEquals(activity.getString(R.string.ride_cockpit_telemetry_lost), status)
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
        val nowMs = systemNowMs()
        val telemetry = checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            vescWarning = MobileVescRideWarningDto.DUTY_PUSHBACK,
            rideWarningSeverity = MobileHorizonWarningSeverityDto.CAUTION,
        )
        val presentation = base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    transport = MobileConnectionTransportStateDto.CONNECTED,
                ),
                identity = identity,
            )),
            telemetry = telemetry,
        )

        ride.render(presentation)
        layoutRide(ride)
        val banner = tagged<View>(ride, "ride.cockpit.warning")
        assertEquals(View.VISIBLE, banner.visibility)
        assertEquals(HorizonTokens.WARNING_CAUTION, (banner.background as GradientDrawable).color?.defaultColor)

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
        assertEquals(HorizonTokens.WARNING_ALARM, (banner.background as GradientDrawable).color?.defaultColor)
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

    @Test
    fun reattachmentRerendersWhenSeparatelyTimestampedAssistContextExpiresWhileDetached() = withRide { activity, ride ->
        ShadowSystemClock.advanceBy(Duration.ofSeconds(5))
        val renderedNowMs = systemNowMs()
        val assistObservedAt = renderedNowMs - 1_500UL
        val aggregateAt = renderedNowMs
        val telemetry = verifiedVescTelemetry(
            nowMs = renderedNowMs,
            atMs = aggregateAt,
            speedObservedAtMs = aggregateAt,
            powerObservedAtMs = aggregateAt,
            batteryCurrentObservedAtMs = aggregateAt,
            voltageObservedAtMs = aggregateAt,
        ).copy(
            ebikeAssistLevel = EbikeAssistLevelReading(
                value = EbikeAssistLevel(value = 3u.toUByte()),
                source = MobileValueSourceDto.REPORTED,
                quality = MobileValueQualityDto.KNOWN,
                verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
            ),
            ebikeAssistLevelObservedAtMs = MobileMonotonicMillisDto(assistObservedAt),
        )
        ride.render(
            verifiedVescPresentation(
                vehicleKind = MobileVehicleKindDto.EBIKE,
                vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                telemetry = telemetry,
            ),
        )
        layoutRide(ride)

        val context = tagged<TextView>(ride, "ride.hero.context")
        assertEquals(activity.getString(R.string.ride_horizon_ebike_assist_level, 3), context.text.toString())

        val parent = ride.parent as ViewGroup
        parent.removeView(ride)
        Shadows.shadowOf(Looper.getMainLooper()).idle()

        ShadowSystemClock.advanceBy(Duration.ofMillis(700))
        val reattachNowMs = systemNowMs()
        assertTrue(reattachNowMs - assistObservedAt > 2_000UL)
        assertTrue(reattachNowMs - aggregateAt <= 2_000UL)

        activity.setContentView(ride)
        layoutRide(ride)
        Shadows.shadowOf(Looper.getMainLooper()).idle()

        // Refresh aggregate and main instrument timestamps after the reattached layout has
        // settled. The older assist timestamp remains expired, so it cannot return to context.
        val refreshedAtMs = MobileMonotonicMillisDto(systemNowMs())
        ride.render(
            verifiedVescPresentation(
                vehicleKind = MobileVehicleKindDto.EBIKE,
                vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
                telemetry = telemetry.copy(
                    atMs = refreshedAtMs,
                    speedObservedAtMs = refreshedAtMs,
                    powerObservedAtMs = refreshedAtMs,
                    batteryCurrentObservedAtMs = refreshedAtMs,
                    voltageObservedAtMs = refreshedAtMs,
                ),
            ),
        )

        val reattachedContext = tagged<TextView>(ride, "ride.hero.context")
        val contextText = reattachedContext.text?.toString().orEmpty()
        val restoredText = activity.getString(R.string.ride_horizon_signal_restored)
        assertTrue(contextText.isBlank() || contextText == restoredText)
        val status = ride.contentDescription?.toString().orEmpty()
        assertNotEquals(activity.getString(R.string.ride_cockpit_telemetry_lost), status)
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

    private fun powerFlowProjection(view: HorizonPowerFlowView): MobileHorizonPowerFlowDto? =
        privateField(view, "projection")

    private fun systemNowMs(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

    private fun verifiedVescPresentation(
        vehicleKind: MobileVehicleKindDto,
        vescApplication: MobileVescApplicationDiscoveryDto,
        telemetry: MobileTelemetrySnapshotDto,
    ) = productionReplayPresentation().let { base ->
        val session = checkNotNull(base.session)
        base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    transport = MobileConnectionTransportStateDto.CONNECTED,
                ),
                identity = checkNotNull(session.identity).copy(
                    protocol = MobileProtocolFamilyDto.VESC,
                    vehicleKind = vehicleKind,
                    classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                    classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                    vescApplication = vescApplication,
                    vescApplicationQuery = null,
                ),
            )),
            telemetry = telemetry,
        )
    }

    private fun verifiedVescTelemetry(
        nowMs: ULong,
        atMs: ULong,
        speedObservedAtMs: ULong,
        powerObservedAtMs: ULong,
        batteryCurrentObservedAtMs: ULong,
        voltageObservedAtMs: ULong,
    ): MobileTelemetrySnapshotDto {
        val base = productionReplayPresentation()
        return checkNotNull(base.telemetry).copy(
            atMs = MobileMonotonicMillisDto(atMs),
            speed = SpeedReading(
                Speed(8_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.SOURCE_VERIFIED,
            ),
            speedObservedAtMs = MobileMonotonicMillisDto(speedObservedAtMs),
            operatingState = RideOperatingState.RIDING,
            power = PowerReading(
                Power(720_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
            powerObservedAtMs = MobileMonotonicMillisDto(powerObservedAtMs),
            batteryCurrent = BatteryCurrentReading(
                BatteryCurrent.CurrentOut(100u),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            batteryCurrentObservedAtMs = MobileMonotonicMillisDto(batteryCurrentObservedAtMs),
            voltage = VoltageReading(
                Voltage(72_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            ),
            voltageObservedAtMs = MobileMonotonicMillisDto(voltageObservedAtMs),
        )
    }
}
