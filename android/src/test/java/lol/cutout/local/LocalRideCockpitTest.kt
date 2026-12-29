package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import lol.cutout.ffitest.hasFootpadRidge
import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.HorizonTokens
import lol.cutout.HorizonAlertLevel
import lol.cutout.MainActivity
import lol.cutout.PevSession
import lol.cutout.R
import lol.cutout.RideCockpitPalette
import lol.cutout.RideDashboardView
import lol.cutout.RideDisplaySettingsDialog
import lol.cutout.ffitest.productionReplayPresentation
import lol.cutout.smoke.eucReplayGatt
import lol.cutout.smoke.eucReplayInputs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import org.robolectric.shadows.ShadowLooper
import uniffi.cutout_mobile_ffi.Angle
import uniffi.cutout_mobile_ffi.AngleReading
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.DutyCycle
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
import uniffi.cutout_mobile_ffi.MobileChargeModeDto
import uniffi.cutout_mobile_ffi.MobileChargeModeReadingDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationState
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescRideOperatingModeDto
import uniffi.cutout_mobile_ffi.MobileVescRideStopReasonDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
import uniffi.cutout_mobile_ffi.PhaseCurrent
import uniffi.cutout_mobile_ffi.PhaseCurrentReading
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageDelta
import uniffi.cutout_mobile_ffi.VoltageDeltaReading
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.zip.CRC32

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideCockpitTest {

    @Test
    fun parkedRefloatFootpadStopDoesNotAlarmAndHeadroomKeepsRemainingSemantics() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()
            ride.applyDisplayPreferences(
                mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ONEWHEEL).copy(alarmHeadroomPermille = 200u),
            )

            fun refloat(
                state: RideOperatingState,
                speedMmPerS: Int,
                pwmPermille: Short?,
                stop: MobileVescRideStopReasonDto,
                warning: MobileVescRideWarningDto = MobileVescRideWarningDto.NONE,
            ): lol.cutout.BlePresentation {
                val base = freshReplay()
                val session = checkNotNull(base.session)
                val telemetry = checkNotNull(base.telemetry)
                val now = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
                return base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                        identity = checkNotNull(session.identity).copy(
                            protocol = MobileProtocolFamilyDto.VESC,
                            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                        ),
                    )),
                    telemetry = telemetry.copy(
                        atMs = MobileMonotonicMillisDto(now),
                        speedObservedAtMs = MobileMonotonicMillisDto(now),
                        speed = SpeedReading(
                            Speed(speedMmPerS), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        pwm = pwmPermille?.let(::DutyCycle),
                        operatingState = state,
                        vescWarning = warning,
                        vescStopReason = stop,
                        vescOperatingMode = MobileVescRideOperatingModeDto.NORMAL,
                    ),
                )
            }

            ride.render(refloat(
                RideOperatingState.PARKED, 0, 0, MobileVescRideStopReasonDto.SWITCH_FULL,
            ))
            layoutView(ride, 1080, 2200)
            assertEquals(HorizonAlertLevel.NONE, ride.horizonAlertLevel())
            assertEquals(View.GONE, tagged<View>(ride, "ride.cockpit.warning").visibility)
            assertTrue(ride.contentDescription.toString().contains(CutoutUi(context).label("vesc.stop.switch_full")))
            val healthyHeadroom = children(tagged<View>(ride, "euc.ride.headroom"))
                .filterIsInstance<TextView>().first { it.text.toString() == "100%" }
            assertEquals(HorizonTokens.INK, healthyHeadroom.currentTextColor)

            ride.render(refloat(
                RideOperatingState.RIDING, 5_000, 0, MobileVescRideStopReasonDto.SWITCH_FULL,
            ))
            layoutView(ride, 1080, 2200)
            assertEquals(HorizonAlertLevel.ALARM, ride.horizonAlertLevel())
            assertTrue(hasText(tagged<View>(ride, "ride.cockpit.warning"), CutoutUi(context).label("vesc.stop.switch_full")))

            ride.render(refloat(
                RideOperatingState.RIDING, 5_000, 900, MobileVescRideStopReasonDto.NONE,
            ))
            layoutView(ride, 1080, 2200)
            assertEquals(HorizonAlertLevel.ALARM, ride.horizonAlertLevel())
            assertTrue(hasText(tagged<View>(ride, "ride.cockpit.warning"), CutoutUi(context).label("euc.warning.reduce_acceleration")))

            ride.render(refloat(
                RideOperatingState.PARKED, 0, null, MobileVescRideStopReasonDto.SWITCH_FULL,
            ))
            layoutView(ride, 1080, 2200)
            assertEquals(HorizonAlertLevel.NONE, ride.horizonAlertLevel())
            val unavailableHeadroom = children(tagged<View>(ride, "euc.ride.headroom"))
                .filterIsInstance<TextView>().first { it.text.toString() == "--" }
            assertEquals(HorizonTokens.MUTED, unavailableHeadroom.currentTextColor)

            ride.render(refloat(
                RideOperatingState.PARKED, 0, 0, MobileVescRideStopReasonDto.SWITCH_FULL,
                MobileVescRideWarningDto.LOW_VOLTAGE,
            ))
            layoutView(ride, 1080, 2200)
            assertEquals(HorizonAlertLevel.ALARM, ride.horizonAlertLevel())
            assertTrue(hasText(tagged<View>(ride, "ride.cockpit.warning"), CutoutUi(context).label("vesc.warning.low_voltage")))
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun thermalWarningsUseOnlyNamedSensorsAndNormalSummaryShowsHottestFreshReading() {
        val context = configuredContext(RuntimeEnvironment.getApplication(), dark = true)
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        try {
            val ride = RideDashboardView(context, {}, {})
            controller.get().setContentView(ride)
            controller.visible()
            val replay = freshReplay()
            val session = checkNotNull(replay.session)
            val wheel = replay.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    identity = checkNotNull(session.identity).copy(
                        protocol = MobileProtocolFamilyDto.VESC,
                        vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                        vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                    ),
                )),
            )
            fun temperature(celsius: Int) = TemperatureReading(
                Temperature(celsius * 1_000),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )
            fun render(warning: MobileVescRideWarningDto, motorTemperatureFresh: Boolean = false) {
                val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong())
                ride.render(wheel.copy(telemetry = checkNotNull(wheel.telemetry).copy(
                    atMs = now,
                    vescWarning = warning,
                    controllerTemperature = temperature(39),
                    controllerTemperatureObservedAtMs = now,
                    motorTemperature = temperature(80),
                    motorTemperatureObservedAtMs = now.takeIf { motorTemperatureFresh },
                    batteryTemperature = temperature(43),
                    batteryTemperatureObservedAtMs = now,
                )))
                layoutView(ride, 1080, 2200)
            }
            val rangeLabel = context.getString(R.string.ride_horizon_estimated_range)
            val tag = "ride.horizon.metric.range"
            render(MobileVescRideWarningDto.LOW_VOLTAGE)
            assertEquals(rangeLabel, tagged<TextView>(ride, "$tag.label").text.toString())
            val unavailable = context.getString(R.string.unavailable)
            val ui = CutoutUi(context)
            val expectedWarningReadings = listOf(
                Triple(
                    MobileVescRideWarningDto.MOSFET_TEMPERATURE,
                    ui.label("vesc.metric.controller_temperature"),
                    "39",
                ),
                Triple(
                    MobileVescRideWarningDto.MOTOR_TEMPERATURE,
                    ui.label("vesc.metric.motor_temperature"),
                    unavailable,
                ),
                Triple(
                    MobileVescRideWarningDto.TEMPERATURE_PUSHBACK,
                    context.getString(R.string.temperature),
                    unavailable,
                ),
            )
            for ((warning, expectedLabel, expectedValue) in expectedWarningReadings) {
                render(warning)
                assertEquals(expectedLabel, tagged<TextView>(ride, "$tag.label").text.toString())
                assertEquals(expectedValue, tagged<TextView>(ride, tag).text.toString())
                assertFalse(ride.currentDetailsSnapshot().any { it.label == rangeLabel })
            }
            assertTrue(hasText(tagged<View>(ride, "ride.cockpit.warning"), ui.label("vesc.warning.temperature_pushback")))
            render(MobileVescRideWarningDto.MOTOR_TEMPERATURE, motorTemperatureFresh = true)
            assertEquals(
                ui.label("vesc.metric.motor_temperature"),
                tagged<TextView>(ride, "$tag.label").text.toString(),
            )
            assertEquals("80", tagged<TextView>(ride, tag).text.toString())
            assertFalse(ride.currentDetailsSnapshot().any { it.label == rangeLabel })
            render(MobileVescRideWarningDto.NONE)
            assertEquals(rangeLabel, tagged<TextView>(ride, "$tag.label").text.toString())
            assertTrue(ride.currentDetailsSnapshot().any { it.label == rangeLabel })

            ride.applyDisplayPreferences(ride.currentDisplayPreferences().copy(showEstimatedRange = false))
            render(MobileVescRideWarningDto.NONE)
            assertEquals(context.getString(R.string.temperature), tagged<TextView>(ride, "$tag.label").text.toString())
            assertEquals("43", tagged<TextView>(ride, tag).text.toString())
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun horizonFaceRendersCleanlyInDarkAndDaylightAcrossSavedPaletteChoices() {
        val app = RuntimeEnvironment.getApplication()
        val base = freshReplay()
        val stateSignatures = mutableSetOf<Int>()
        assertEquals(listOf(MobileRideFaceStyleDto.HORIZON), MobileRideFaceStyleDto.entries)

        for (dark in listOf(false, true)) {
            val controller = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = controller.get()
            try {
                val context = configuredContext(app, dark)
                val ride = RideDashboardView(context, {}, {}, onOpenDisplaySettings = {})
                activity.setContentView(ride)
                controller.visible()

                for (palette in MobileRidePaletteDto.entries) {
                    val prefs = mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
                        faceStyle = MobileRideFaceStyleDto.HORIZON,
                        palette = palette,
                        showSessionStrip = true,
                        alarmHeadroomPermille = 200u,
                    )
                    ride.applyDisplayPreferences(prefs)
                    ride.render(base)

                    val density = context.resources.displayMetrics.density
                    val w = (393 * density).toInt()
                    val h = (852 * density).toInt()
                    layoutView(ride, w, h)

                    assertTrue(tagged<View>(ride, "ride.hero.speed").width > 0)
                    assertTrue(tagged<View>(ride, "ride.readings.open").width > 0)
                    val bitmap = drawToBitmap(ride, w, h)
                    try {
                        val nonBg = countNonBackgroundPixels(bitmap, HorizonTokens.CANVAS)
                        assertTrue("HORIZON/$palette/$dark rendered too few foreground pixels ($nonBg)", nonBg > 500)
                        stateSignatures += bitmapPixelSignature(bitmap)
                    } finally {
                        bitmap.recycle()
                    }
                }
            } finally {
                controller.pause().stop().destroy()
            }
        }
        assertEquals("Saved palette choices must not change the Horizon face", 1, stateSignatures.size)
    }

    @Test
    fun everyVehicleKindAndSystemFontScaleUsesTheHorizonRideFace() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            for (fontScale in listOf(0.85f, 1f, 1.5f, 2f)) {
                val configuration = Configuration(app.resources.configuration).apply {
                    this.fontScale = fontScale
                }
                val context = app.createConfigurationContext(configuration)
                val ride = RideDashboardView(context, {}, {})
                activity.setContentView(ride)
                controller.visible()
                val widthPx = (393 * context.resources.displayMetrics.density).toInt()
                val heightPx = (852 * context.resources.displayMetrics.density).toInt()

                for (vehicleKind in MobileVehicleKindDto.entries) {
                    val presentation = freshReplay().let { replay ->
                        val session = checkNotNull(replay.session)
                        replay.copy(
                            link = fixtureLink(session.copy(
                                identity = checkNotNull(session.identity).copy(vehicleKind = vehicleKind),
                            )),
                        )
                    }
                    ride.applyDisplayPreferences(mobileDefaultRideDisplayPreferences(vehicleKind))
                    ride.render(presentation)
                    layoutView(ride, widthPx, heightPx)

                    assertEquals(
                        "Horizon logo missing for $vehicleKind at font scale $fontScale",
                        true,
                        children(ride).any { it.tag == "ride.horizon.logo" },
                    )
                    assertTrue("Horizon speed missing for $vehicleKind at font scale $fontScale", children(ride).any { it.tag == "ride.hero.speed" })
                    assertTrue("Horizon battery missing for $vehicleKind at font scale $fontScale", children(ride).any { it.tag == "ride.readings.open" })
                }
            }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun horizonCruisePushAlarmAndLandscapeStatesRenderDistinctlyAndPreserveTripOnLoss() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            val base = freshReplay()
            val session = checkNotNull(base.session)
            val telemetry = checkNotNull(base.telemetry)
            val tripReading = DistanceReading(
                Distance(27_197_000UL),
                MobileValueSourceDto.REPORTED,
                MobileValueQualityDto.KNOWN,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )
            fun sampleAt(pwmPermille: Short, speedMmPerS: Int): lol.cutout.BlePresentation {
                val now = SystemClock.elapsedRealtime().toULong()
                return base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    )),
                    telemetry = telemetry.copy(
                        atMs = MobileMonotonicMillisDto(now),
                        speedObservedAtMs = MobileMonotonicMillisDto(now),
                        speed = SpeedReading(
                            Speed(speedMmPerS),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        pwm = DutyCycle(pwmPermille),
                        tripDistance = tripReading,
                        operatingState = RideOperatingState.RIDING,
                    ),
                )
            }

            ride.applyDisplayPreferences(
                mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
                    alarmHeadroomPermille = 200u,
                ),
            )

            // 1. Cruise (58% headroom): no warning band
            ride.render(sampleAt(pwmPermille = 420, speedMmPerS = 12_700))
            layoutView(ride, 1080, 2200)
            val warning = tagged<View>(ride, "ride.cockpit.warning")
            assertEquals(View.GONE, warning.visibility)
            val cruiseTrip = tagged<TextView>(ride, "ride.horizon.metric.trip").text.toString()
            val cruiseUnit = tagged<TextView>(ride, "ride.horizon.metric.trip.unit").text.toString()
            assertFalse(cruiseTrip == context.getString(R.string.unavailable))

            // 2. Push / Low headroom (26% headroom <= 20% + 12%, above alarm and before ReduceAcceleration at 25%): amber Low headroom band
            ride.render(sampleAt(pwmPermille = 740, speedMmPerS = 16_180))
            layoutView(ride, 1080, 2200)
            assertEquals(View.VISIBLE, warning.visibility)
            assertTrue(hasText(warning, context.getString(R.string.ride_cockpit_low_headroom)))

            // 3. Alarm (11% headroom <= 20%): coral warning band
            ride.render(sampleAt(pwmPermille = 890, speedMmPerS = 18_240))
            layoutView(ride, 1080, 2200)
            assertEquals(View.VISIBLE, warning.visibility)
            assertTrue(hasText(warning, CutoutUi(context).label("euc.warning.reduce_acceleration")))

            // 4. Stale / Telemetry lost: Trip is preserved and live-only metrics clear.
            org.robolectric.shadows.ShadowSystemClock.advanceBy(Duration.ofMillis(3_500))
            ride.render(sampleAt(pwmPermille = 890, speedMmPerS = 18_240).let {
                val oldTs = MobileMonotonicMillisDto((SystemClock.elapsedRealtime() - 3_500L).toULong())
                it.copy(telemetry = checkNotNull(it.telemetry).copy(atMs = oldTs, speedObservedAtMs = oldTs))
            })
            layoutView(ride, 1080, 2200)
            assertEquals(View.GONE, warning.visibility)
            val staleHero = tagged<TextView>(ride, "ride.hero.speed.state")
            assertEquals(View.VISIBLE, staleHero.visibility)
            assertEquals("Data stale", staleHero.text.toString())
            assertEquals(staleHero.text.toString(), tagged<View>(ride, "ride.hero.announcement").contentDescription?.toString())
            assertEquals("$cruiseTrip $cruiseUnit", tagged<TextView>(ride, "ride.horizon.metric.trip").text.toString())
            val unavailable = context.getString(R.string.unavailable)
            assertEquals(unavailable, tagged<TextView>(ride, "ride.horizon.metric.power").text.toString())
            assertEquals("—", tagged<TextView>(ride, "ride.horizon.metric.efficiency").text.toString())
            assertEquals("—", tagged<TextView>(ride, "ride.horizon.metric.range").text.toString())

            // 5. Landscape 2-column split measures cleanly
            ride.render(sampleAt(pwmPermille = 420, speedMmPerS = 12_700))
            layoutView(ride, 2200, 1080)
            assertTrue(tagged<View>(ride, "ride.hero.speed").width > 0)
            assertTrue(tagged<View>(ride, "ride.readings.open").width > 0)
            assertTrue(tagged<View>(ride, "ride.horizon.more_readings").width > 0)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun staleTelemetryClearsLiveSpeedAndShowsTelemetryLost() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            val t0 = SystemClock.elapsedRealtime().toULong()
            val fresh = productionReplayPresentation().let { replay ->
                val session = checkNotNull(replay.session)
                replay.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    )),
                    telemetry = checkNotNull(replay.telemetry).copy(
                        atMs = MobileMonotonicMillisDto(t0),
                        speedObservedAtMs = MobileMonotonicMillisDto(t0),
                        speed = SpeedReading(
                            Speed(12_000),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        tripDistance = DistanceReading(
                            Distance(3_218_688UL),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        pwm = DutyCycle(350),
                        operatingState = RideOperatingState.RIDING,
                    ),
                )
            }
            ride.render(fresh)
            layoutView(ride, 1080, 2200)

            val speed = tagged<TextView>(ride, "ride.hero.speed")
            check(speed.text.toString() != context.getString(R.string.unavailable)) {
                "Fresh telemetry should show live speed"
            }

            // Advance monotonic clock past the 2-second freshness window.
            org.robolectric.shadows.ShadowSystemClock.advanceBy(Duration.ofMillis(3_500))

            ride.render(fresh)
            layoutView(ride, 1080, 2200)

            check(speed.text.toString() == context.getString(R.string.unavailable)) {
                "Stale telemetry did not clear speed readout, got ${speed.text}"
            }
            val warning = tagged<View>(ride, "ride.cockpit.warning")
            assertEquals(View.GONE, warning.visibility)
            val staleHero = tagged<TextView>(ride, "ride.hero.speed.state")
            assertEquals(View.VISIBLE, staleHero.visibility)
            assertEquals("Data stale", staleHero.text.toString())
            assertEquals(staleHero.text.toString(), tagged<View>(ride, "ride.hero.announcement").contentDescription?.toString())
            assertEquals("2.0 mi", tagged<TextView>(ride, "ride.horizon.metric.trip").text.toString())
            ride.applyDisplayPreferences(
                mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(useMetricUnits = true),
            )
            assertEquals("3.2 km", tagged<TextView>(ride, "ride.horizon.metric.trip").text.toString())
            assertEquals(View.GONE, tagged<TextView>(ride, "ride.horizon.metric.trip.unit").visibility)
            assertEquals(context.getString(R.string.unavailable), speed.text.toString())
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun customizableTilesAndSessionStripToggleOnAndOffAndShowWarningBanner() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            val context = configuredContext(app, dark = false)
            val ride = RideDashboardView(context, {}, {})
            activity.setContentView(ride)
            controller.visible()

            val t0 = SystemClock.elapsedRealtime().toULong()
            val replay = productionReplayPresentation()
            val session = checkNotNull(replay.session)
            val bmsWithSpread = MobileBmsSnapshotDto(
                2u, 2u, MobileReadbackAvailabilityDto.AVAILABLE,
                MobileBmsTopologyDto("24S4P", 24u, 4u, 1u, 1u, MobileBmsTopologyConfidenceDto.VERIFIED),
                null, null, null, null, null, null, null, null, null,
                VoltageDeltaReading(
                    VoltageDelta(18),
                    MobileValueSourceDto.REPORTED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.SOURCE_VERIFIED,
                ),
                1u, null, emptyList(), null, null, null, null, null,
                emptyList(), emptyList(), emptyList(), null, null,
            )

            // High PWM (90% -> 10% headroom) triggers REDUCE_ACCELERATION warning banner.
            val presentation = replay.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                )),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(t0),
                    speedObservedAtMs = MobileMonotonicMillisDto(t0),
                    speed = SpeedReading(
                        Speed(13_411),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    controllerTemperature = TemperatureReading(
                        Temperature(41_000),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    controllerTemperatureObservedAtMs = MobileMonotonicMillisDto(t0),
                    pwm = DutyCycle(900),
                    operatingState = RideOperatingState.RIDING,
                    motorCurrent = PhaseCurrentReading(
                        PhaseCurrent(42_500),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    pitch = AngleReading(
                        Angle(2_500),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    roll = AngleReading(
                        Angle(-1_200),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    distance = DistanceReading(
                        Distance(48_280_000UL),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    tripDistance = DistanceReading(
                        Distance(3_218_000UL),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    batteryLevelReported = BatteryLevelReading(
                        BatteryLevel(80u),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                ),
                bms = bmsWithSpread,
            )

            val locState = MobilePhoneLocationState()
            locState.ingestAt(
                MobilePhoneLocationSampleDto(
                    wallClockUnixMs = 1_700_000_000_000UL,
                    sourceTimestampUnixSeconds = null,
                    latitudeDegrees = 39.7392358,
                    longitudeDegrees = -104.990251,
                    altitudeMeters = 1_609.344,
                    horizontalAccuracyMeters = 1.0,
                    verticalAccuracyMeters = 1.0,
                    speedMetersPerSecond = 8.9408,
                    speedAccuracyMetersPerSecond = 0.2,
                    courseDegrees = 90.0,
                    courseAccuracyDegrees = 2.0,
                ),
                1_000UL,
            )
            ride.renderPhoneSpeed(locState.currentReadbackAt(1_000UL))

            val customPrefs = MobileRideDisplayPreferencesDto(
                faceStyle = MobileRideFaceStyleDto.HORIZON,
                palette = MobileRidePaletteDto.GRAPHITE_SIGNAL,
                tiles = listOf(
                    MobileRideTelemetryTileKindDto.PACK_VOLTAGE,
                    MobileRideTelemetryTileKindDto.MOTOR_CURRENT,
                    MobileRideTelemetryTileKindDto.PITCH,
                    MobileRideTelemetryTileKindDto.ROLL,
                    MobileRideTelemetryTileKindDto.GPS_SPEED,
                    MobileRideTelemetryTileKindDto.CELL_SPREAD,
                ),
                showSessionStrip = true,
                showEstimatedRange = true,
                useMetricUnits = false,
                alarmHeadroomPermille = 250u,
            )
            ride.applyDisplayPreferences(customPrefs)
            ride.render(presentation)
            layoutView(ride, 1080, 2200)

            val moreToggle = tagged<View>(ride, "ride.horizon.more_readings")
            assertEquals(View.VISIBLE, moreToggle.visibility)
            val strip = tagged<View>(ride, "ride.cockpit.session_strip")
            val deck = tagged<View>(ride, "ride.cockpit.tile_deck")
            assertFalse("Horizon resting layout should keep extra readings collapsed", strip.isShown)
            assertFalse("Horizon resting layout should keep tile deck collapsed", deck.isShown)

            moreToggle.performClick()
            layoutView(ride, 1080, 2200)
            assertEquals(View.VISIBLE, strip.visibility)
            assertTrue("Session strip should show peak PWM 90%", hasText(strip, "90%"))

            assertEquals(View.VISIBLE, deck.visibility)
            assertEquals("18 mV", tagged<TextView>(deck, "ride.metric.tile.cell_spread").text.toString())
            assertEquals("42.5 A", tagged<TextView>(deck, "ride.metric.tile.motor_current").text.toString())
            assertEquals("2.5°", tagged<TextView>(deck, "ride.metric.tile.pitch").text.toString())
            assertEquals("-1.2°", tagged<TextView>(deck, "ride.metric.tile.roll").text.toString())
            assertTrue(tagged<TextView>(deck, "ride.metric.tile.gps_speed").text.toString().startsWith("20.0"))

            ride.applyDisplayPreferences(customPrefs.copy(useMetricUnits = true))
            ride.render(presentation)
            layoutView(ride, 1080, 2200)
            assertEquals("km/h", tagged<TextView>(ride, "ride.hero.speed.unit").text.toString())
            assertTrue(tagged<TextView>(ride, "ride.hero.speed").text.toString().startsWith("48.3"))
            assertTrue(tagged<TextView>(deck, "ride.metric.tile.gps_speed").text.toString().startsWith("32.2"))
            assertEquals("km", tagged<TextView>(ride, "ride.horizon.metric.trip.unit").text.toString())

            val warningBanner = tagged<View>(ride, "ride.cockpit.warning")
            assertEquals(View.VISIBLE, warningBanner.visibility)
            assertEquals(View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE, warningBanner.accessibilityLiveRegion)
            assertTrue(hasText(warningBanner, CutoutUi(context).label("euc.warning.reduce_acceleration")))

            val efficiencyBeforeRangeToggle = tagged<TextView>(ride, "ride.horizon.metric.efficiency").text.toString()
            ride.applyDisplayPreferences(customPrefs.copy(showEstimatedRange = false))
            ride.render(presentation)
            layoutView(ride, 1080, 2200)
            assertEquals(
                context.getString(R.string.temperature),
                tagged<TextView>(ride, "ride.horizon.metric.range.label").text.toString(),
            )
            assertEquals("41", tagged<TextView>(ride, "ride.horizon.metric.range").text.toString())
            assertEquals("°C", tagged<TextView>(ride, "ride.horizon.metric.range.unit").text.toString())
            assertEquals(efficiencyBeforeRangeToggle, tagged<TextView>(ride, "ride.horizon.metric.efficiency").text.toString())

            // Toggle session strip off and clear tiles
            ride.applyDisplayPreferences(customPrefs.copy(showSessionStrip = false, tiles = emptyList()))
            layoutView(ride, 1080, 2200)
            assertEquals(View.GONE, strip.visibility)
            assertEquals(View.GONE, deck.visibility)
            assertFalse(moreToggle.isClickable)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun failedDisplayLoadLeavesTheEditorDisabledUntilRetry() {
        val store = uniffi.cutout_mobile_ffi.MobileRideDisplayStore()
        store.select("board", MobileVehicleKindDto.ONEWHEEL, true)
        val pending = store.openEditor()
        assertFalse(pending.editable)
        store.flush(null)
        val failed = store.resumeEditor(pending.revision, pending.status)
        assertFalse(failed.editable)
        assertEquals(uniffi.cutout_mobile_ffi.MobileRideDisplayEditStatus.LOAD_FAILED, failed.status)
        assertEquals(uniffi.cutout_mobile_ffi.MobileRideDisplayEditStatus.LOADING, store.retryEditor(failed.revision).status)
    }

    @Test
    fun rideDisplayPreferencesRoundTripThroughRustDatabaseAndDialog() {
        val app = RuntimeEnvironment.getApplication() as CutoutApplication
        val deviceId = "cockpit-roundtrip-wheel"
        val custom = MobileRideDisplayPreferencesDto(
            faceStyle = MobileRideFaceStyleDto.HORIZON,
            palette = MobileRidePaletteDto.GRAPHITE_SIGNAL,
            tiles = listOf(
                MobileRideTelemetryTileKindDto.CELL_SPREAD,
                MobileRideTelemetryTileKindDto.PACK_VOLTAGE,
                MobileRideTelemetryTileKindDto.POWER,
            ),
            showSessionStrip = false,
            showEstimatedRange = false,
            useMetricUnits = true,
            alarmHeadroomPermille = 300u,
        )

        val dbLatch = CountDownLatch(1)
        var loaded: MobileRideDisplayPreferencesDto? = null
        app.rides.withDatabase({ db ->
            db.saveRideDisplayPreferences(deviceId, custom)
            db.rideDisplayPreferences(deviceId, MobileVehicleKindDto.ELECTRIC_UNICYCLE)
        }) { result ->
            loaded = result.getOrThrow()
            dbLatch.countDown()
        }
        assertTrue(
            "Timed out waiting for RideDisplayPreferences database round-trip",
            awaitWithMainLooper(dbLatch, 10, TimeUnit.SECONDS),
        )
        check(loaded == custom) { "Persisted preferences mismatch: expected $custom, got $loaded" }

        // Exercise RideDisplaySettingsDialog.
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            var savedFromDialog: MobileRideDisplayPreferencesDto? = null
            val saveLatch = CountDownLatch(1)
            val dialog = RideDisplaySettingsDialog.show(
                context = activity,
                app = app,
                store = uniffi.cutout_mobile_ffi.MobileRideDisplayStore().apply {
                    select(deviceId, MobileVehicleKindDto.ELECTRIC_UNICYCLE, true)
                },
                vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                onPreferencesSaved = { prefs ->
                    savedFromDialog = prefs
                    saveLatch.countDown()
                },
            )

            ShadowLooper.idleMainLooper()
            val decor = checkNotNull(dialog.window?.decorView)
            assertTrue("Timed out waiting for scene preferences", awaitCondition {
                tagged<Switch>(decor, "ride.display.session_strip").isEnabled
            })
            assertTrue(children(decor).filterIsInstance<TextView>().any { it.text.endsWith(" · Horizon") })
            assertFalse(hasText(decor, "Trail Pine"))
            assertFalse(hasText(decor, "Graphite Signal"))
            assertFalse(children(decor).any { it.tag == "ride.display.palette.trail_pine" })
            assertNull(children(decor).firstOrNull { it.tag == "ride.display.envelope_ribbon" })
            assertNull(children(decor).firstOrNull { it.tag == "ride.display.face.horizon" })
            assertTrue(tagged<View>(decor, "ride.display.additional").performClick())
            assertNull(decor.findViewWithTag<View>("ride.display.save"))
            val seasons = tagged<ViewGroup>(decor, "ride.display.horizon.season")
            val autumn = uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto.AUTUMN
            assertTrue(seasons.getChildAt(autumn.ordinal).performClick())
            tagged<SeekBar>(decor, "ride.display.alarm_seekbar").progress = 10 // 15% = 150 permille
            tagged<Switch>(decor, "ride.display.session_strip").isChecked = true
            tagged<Switch>(decor, "ride.display.estimated_range").isChecked = true
            assertTrue(tagged<Switch>(decor, "ride.display.metric_units").isChecked)
            tagged<Switch>(decor, "ride.display.metric_units").isChecked = false
            val motorTempCheck = tagged<CheckBox>(decor, "ride.display.tile.motor_temperature")
            motorTempCheck.isChecked = true
            tagged<View>(decor, "nested.back").performClick()

            assertTrue(
                "Timed out waiting for dialog save",
                awaitWithMainLooper(saveLatch, 10, TimeUnit.SECONDS),
            )
            val expectedAfterSave = custom.copy(
                faceStyle = MobileRideFaceStyleDto.HORIZON,
                palette = custom.palette,
                alarmHeadroomPermille = 150u,
                showSessionStrip = true,
                showEstimatedRange = true,
                useMetricUnits = false,
                tiles = custom.tiles + MobileRideTelemetryTileKindDto.MOTOR_TEMPERATURE,
            )
            check(savedFromDialog == expectedAfterSave) {
                "Dialog save produced $savedFromDialog, expected $expectedAfterSave"
            }

            // Re-read from SQLite to confirm persistence
            val verifyLatch = CountDownLatch(1)
            var reloaded: MobileRideDisplayPreferencesDto? = null
            app.rides.withDatabase({ db ->
                db.rideDisplayPreferences(deviceId, MobileVehicleKindDto.ELECTRIC_UNICYCLE) to
                    db.horizonScenePreferences(deviceId)
            }) { result ->
                val (display, scene) = result.getOrThrow()
                reloaded = display
                assertEquals(autumn, scene.season)
                verifyLatch.countDown()
            }
            assertTrue(awaitWithMainLooper(verifyLatch, 10, TimeUnit.SECONDS))
            check(reloaded == expectedAfterSave) { "SQLite did not persist dialog updates: $reloaded" }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun rollingTraceDropoutGapsAndRefloatFootpadWarningRenderCleanly() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            org.robolectric.shadows.ShadowSystemClock.advanceBy(Duration.ofMillis(10_000))
            val tNow = SystemClock.elapsedRealtime().toULong()
            val replay = productionReplayPresentation()
            val session = checkNotNull(replay.session)
            val refloatSession = session.copy(
                connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                identity = checkNotNull(session.identity).copy(
                    protocol = MobileProtocolFamilyDto.VESC,
                    vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                    classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                    classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                    vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                ),
            )

            // Feed samples with an explicit >1.5s dropout gap inside the 10-second window.
            val sampleTimes = listOf(tNow - 6_000UL, tNow - 5_500UL, tNow - 2_500UL, tNow)
            val pwms = listOf(300, 380, 620, 480)
            sampleTimes.zip(pwms).forEach { (at, pwm) ->
                val p = replay.copy(
                    link = fixtureLink(refloatSession),
                    telemetry = checkNotNull(replay.telemetry).copy(
                        atMs = MobileMonotonicMillisDto(at),
                        speedObservedAtMs = MobileMonotonicMillisDto(at),
                        pwm = DutyCycle(pwm.toShort()),
                        operatingState = RideOperatingState.RIDING,
                        vescOperatingMode = MobileVescRideOperatingModeDto.NORMAL,
                        vescWarning = if (at == tNow) MobileVescRideWarningDto.DUTY_PUSHBACK else MobileVescRideWarningDto.NONE,
                        vescStopReason = MobileVescRideStopReasonDto.NONE,
                        footpad = MobileFootpadTelemetryDto(1u, MobileFootpadContactState.BOTH, null, null),
                        footpadContactObservedAtMs = MobileMonotonicMillisDto(at),
                    ),
                )
                ride.render(p)
            }

            layoutView(ride, 1080, 2200)
            val footpad = tagged<View>(ride, "ride.horizon.backdrop")
            check(footpad.contentDescription.toString().contains(CutoutUi(context).label("footpad.contact.both")))
            check(hasFootpadRidge(ride))
            val warning = tagged<View>(ride, "ride.cockpit.warning")
            check(warning.visibility == View.VISIBLE)
            check(hasText(warning, CutoutUi(context).label("vesc.warning.duty_pushback")))

            for (face in MobileRideFaceStyleDto.entries) {
                ride.applyDisplayPreferences(ride.currentDisplayPreferences().copy(faceStyle = face))
                layoutView(ride, 1080, 2200)
                val bitmap = drawToBitmap(ride, 1080, 2200)
                try {
                    assertTrue(countNonBackgroundPixels(bitmap, HorizonTokens.CANVAS) > 500)
                } finally {
                    bitmap.recycle()
                }
            }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun silentBleStalenessTimerClearsVehicleReadingsWhilePreservingFreshPhoneGps() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            val t0 = SystemClock.elapsedRealtime().toULong()
            val replay = productionReplayPresentation()
            val session = checkNotNull(replay.session)
            val bmsWithSpread = MobileBmsSnapshotDto(
                2u, 2u, MobileReadbackAvailabilityDto.AVAILABLE,
                MobileBmsTopologyDto("24S4P", 24u, 4u, 1u, 1u, MobileBmsTopologyConfidenceDto.VERIFIED),
                null, null, null, null, null, null, null, null, null,
                VoltageDeltaReading(
                    VoltageDelta(24),
                    MobileValueSourceDto.REPORTED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.SOURCE_VERIFIED,
                ),
                1u, null, emptyList(), null, null, null, null, null,
                emptyList(), emptyList(), emptyList(), null, null,
            )
            val freshVesc = replay.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    identity = checkNotNull(session.identity).copy(
                        protocol = MobileProtocolFamilyDto.VESC,
                        vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                        classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                        classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                        vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                    ),
                )),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(t0),
                    speedObservedAtMs = MobileMonotonicMillisDto(t0),
                    speed = SpeedReading(
                        Speed(11_176),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    pwm = DutyCycle(400),
                    voltage = VoltageReading(
                        Voltage(63_200),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    batteryLevelReported = BatteryLevelReading(
                        BatteryLevel(78u),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(t0),
                    motorCurrent = PhaseCurrentReading(
                        PhaseCurrent(32_000),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    footpad = MobileFootpadTelemetryDto(1u, MobileFootpadContactState.BOTH, null, null),
                    footpadContactObservedAtMs = MobileMonotonicMillisDto(t0),
                    operatingState = RideOperatingState.RIDING,
                ),
                bms = bmsWithSpread,
            )

            ride.applyDisplayPreferences(
                mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ONEWHEEL).copy(
                    tiles = listOf(
                        MobileRideTelemetryTileKindDto.PACK_VOLTAGE,
                        MobileRideTelemetryTileKindDto.MOTOR_CURRENT,
                        MobileRideTelemetryTileKindDto.CELL_SPREAD,
                        MobileRideTelemetryTileKindDto.GPS_SPEED,
                    ),
                ),
            )
            ride.render(freshVesc)

            val locState = MobilePhoneLocationState()
            locState.ingestAt(
                MobilePhoneLocationSampleDto(
                    wallClockUnixMs = 1_700_000_000_000UL,
                    sourceTimestampUnixSeconds = null,
                    latitudeDegrees = 39.7392358,
                    longitudeDegrees = -104.990251,
                    altitudeMeters = 1_609.344,
                    horizontalAccuracyMeters = 1.0,
                    verticalAccuracyMeters = 1.0,
                    speedMetersPerSecond = 8.9408,
                    speedAccuracyMetersPerSecond = 0.2,
                    courseDegrees = 90.0,
                    courseAccuracyDegrees = 2.0,
                ),
                t0,
            )
            ride.renderPhoneSpeed(locState.currentReadbackAt(t0))
            layoutView(ride, 1080, 2200)

            val unavailable = context.getString(R.string.unavailable)
            val speed = tagged<TextView>(ride, "ride.hero.speed")
            val batteryCard = tagged<View>(ride, "ride.readings.open")
            val footpad = tagged<View>(ride, "ride.horizon.backdrop")
            val packVoltageTile = tagged<TextView>(ride, "ride.metric.tile.pack_voltage")
            val motorCurrentTile = tagged<TextView>(ride, "ride.metric.tile.motor_current")
            val cellSpreadTile = tagged<TextView>(ride, "ride.metric.tile.cell_spread")
            val gpsTile = tagged<TextView>(ride, "ride.metric.tile.gps_speed")

            check(speed.text.toString() != context.getString(R.string.unavailable))
            assertTrue(hasText(batteryCard, "78%"))
            assertTrue(batteryCard.contentDescription.toString().contains("63.2 V"))
            assertTrue(
                batteryCard.contentDescription.toString().contains(
                    context.getString(R.string.ride_cockpit_cell_spread_value, 24),
                ),
            )
            check(footpad.contentDescription.toString().contains(CutoutUi(context).label("footpad.contact.both")))
            check(hasFootpadRidge(ride))
            check(packVoltageTile.text.toString() == "63.2 V")
            check(motorCurrentTile.text.toString() == "32.0 A")
            check(cellSpreadTile.text.toString() == "24 mV")
            check(gpsTile.text.toString().startsWith("20.0"))

            // Do NOT call ride.render(...) again: advance Robolectric looper past 2s so the timer fires on its own.
            ShadowLooper.idleMainLooper(2_100, TimeUnit.MILLISECONDS)

            // Also tick fresh GPS speed after BLE went stale; vehicle tiles must stay cleared while GPS stays live.
            val tAfter = SystemClock.elapsedRealtime().toULong()
            locState.ingestAt(
                MobilePhoneLocationSampleDto(
                    wallClockUnixMs = 1_700_000_002_100UL,
                    sourceTimestampUnixSeconds = null,
                    latitudeDegrees = 39.7393,
                    longitudeDegrees = -104.9902,
                    altitudeMeters = 1_609.344,
                    horizontalAccuracyMeters = 1.0,
                    verticalAccuracyMeters = 1.0,
                    speedMetersPerSecond = 8.9408,
                    speedAccuracyMetersPerSecond = 0.2,
                    courseDegrees = 90.0,
                    courseAccuracyDegrees = 2.0,
                ),
                tAfter,
            )
            ride.renderPhoneSpeed(locState.currentReadbackAt(tAfter))
            layoutView(ride, 1080, 2200)

            val footpadUnavailable = context.getString(R.string.ride_footpad_contact_unavailable)
            val currentSpeed = tagged<TextView>(ride, "ride.hero.speed")
            val currentBatteryCard = tagged<View>(ride, "ride.readings.open")
            val currentFootpad = tagged<View>(ride, "ride.horizon.backdrop")
            val currentPackVoltageTile = tagged<TextView>(ride, "ride.metric.tile.pack_voltage")
            val currentMotorCurrentTile = tagged<TextView>(ride, "ride.metric.tile.motor_current")
            val currentCellSpreadTile = tagged<TextView>(ride, "ride.metric.tile.cell_spread")
            val currentGpsTile = tagged<TextView>(ride, "ride.metric.tile.gps_speed")
            check(currentSpeed.text.toString() == context.getString(R.string.unavailable)) {
                "Expected cleared speed after staleness timer, got ${currentSpeed.text}"
            }
            val warningBanner = tagged<View>(ride, "ride.cockpit.warning")
            assertEquals(View.GONE, warningBanner.visibility)
            val staleHero = tagged<TextView>(ride, "ride.hero.speed.state")
            assertEquals(View.VISIBLE, staleHero.visibility)
            assertEquals("Data stale", staleHero.text.toString())
            assertEquals(staleHero.text.toString(), tagged<View>(ride, "ride.hero.announcement").contentDescription?.toString())
            assertFalse("Stale battery card retained old battery reading", hasText(currentBatteryCard, "78%"))
            assertTrue("Stale battery card should show unavailable", hasText(currentBatteryCard, unavailable))
            check(currentFootpad.contentDescription.toString().contains(footpadUnavailable)) {
                "Stale footpad view should report unavailable, got ${currentFootpad.contentDescription}"
            }
            check(currentPackVoltageTile.text.toString() == unavailable) {
                "Stale pack voltage tile was not cleared: ${currentPackVoltageTile.text}"
            }
            check(currentMotorCurrentTile.text.toString() == unavailable) {
                "Stale motor current tile was not cleared: ${currentMotorCurrentTile.text}"
            }
            check(currentCellSpreadTile.text.toString() == unavailable) {
                "Stale BMS cell spread tile was not cleared: ${currentCellSpreadTile.text}"
            }
            check(currentGpsTile.text.toString().startsWith("20.0")) {
                "Fresh GPS speed tile should be preserved, got ${currentGpsTile.text}"
            }
            val detailsValues = ride.currentDetailsSnapshot().associate { it.label to it.value }
            check(detailsValues[CutoutUi(context).label("vesc.metric.battery_voltage")] == unavailable) {
                "Details dialog retained stale voltage: $detailsValues"
            }
            check(detailsValues[CutoutUi(context).label("vesc.metric.motor_current")] == unavailable) {
                "Details dialog retained stale motor current: $detailsValues"
            }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun largeTextHorizonShowsAssertiveWarningBannerForWarningsAndTelemetryLost() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            val baseConfig = Configuration(app.resources.configuration).apply {
                fontScale = 1.6f
            }
            val context = app.createConfigurationContext(baseConfig)
            val ride = RideDashboardView(context, {}, {})
            activity.setContentView(ride)
            controller.visible()

            val t0 = SystemClock.elapsedRealtime().toULong()
            val replay = productionReplayPresentation()
            val session = checkNotNull(replay.session)
            val highPwm = replay.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                )),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(t0),
                    speedObservedAtMs = MobileMonotonicMillisDto(t0),
                    pwm = DutyCycle(920),
                    operatingState = RideOperatingState.RIDING,
                ),
            )
            ride.render(highPwm)
            layoutView(ride, 1080, 2200)

            val warningBanner = tagged<View>(ride, "ride.cockpit.warning")
            check(warningBanner.visibility == View.VISIBLE) {
                "Large-text accessible layout omitted warning banner for active guidance warning"
            }
            check(warningBanner.accessibilityLiveRegion == View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE) {
                "Accessible warning banner lacked ACCESSIBILITY_LIVE_REGION_ASSERTIVE"
            }
            check(hasText(warningBanner, CutoutUi(context).label("euc.warning.reduce_acceleration"))) {
                "Large-text warning banner did not show Reduce acceleration"
            }

            // Also verify VESC hardware warning and Telemetry lost clearing in large-text mode.
            val t1 = SystemClock.elapsedRealtime().toULong()
            val vescWarning = highPwm.copy(
                link = fixtureLink(session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    identity = checkNotNull(session.identity).copy(
                        protocol = MobileProtocolFamilyDto.VESC,
                        vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                        classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                        classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                        vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                    ),
                )),
                telemetry = checkNotNull(highPwm.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(t1),
                    speedObservedAtMs = MobileMonotonicMillisDto(t1),
                    vescWarning = MobileVescRideWarningDto.LOW_VOLTAGE,
                ),
            )
            ride.render(vescWarning)
            layoutView(ride, 1080, 2200)
            val accessibleWarning = tagged<View>(ride, "ride.cockpit.warning")
            check(accessibleWarning.visibility == View.VISIBLE)
            check(accessibleWarning.accessibilityLiveRegion == View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE)
            check(hasText(accessibleWarning, CutoutUi(context).label("vesc.warning.low_voltage")))

            ShadowLooper.idleMainLooper(2_100, TimeUnit.MILLISECONDS)
            layoutView(ride, 1080, 2200)
            val staleWarningBanner = tagged<View>(ride, "ride.cockpit.warning")
            assertEquals(View.GONE, staleWarningBanner.visibility)
            val staleHero = tagged<TextView>(ride, "ride.hero.speed.state")
            assertEquals(View.VISIBLE, staleHero.visibility)
            assertEquals("Data stale", staleHero.text.toString())
            assertEquals(staleHero.text.toString(), tagged<View>(ride, "ride.hero.announcement").contentDescription?.toString())
            assertEquals(context.getString(R.string.unavailable), tagged<TextView>(ride, "ride.hero.speed").text.toString())
            assertTrue(tagged<View>(ride, "ride.hero.speed").width > 0)
            assertTrue(tagged<View>(ride, "ride.readings.open").width > 0)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun crossVehicleSwitchResetsDisplayDefaultsAndGuardsStaleAsyncSaveCallback() {
        val app = RuntimeEnvironment.getApplication() as CutoutApplication
        val wheelA = "race-guard-wheel-a"
        val wheelB = "race-guard-wheel-b"
        val wheelC = "race-guard-wheel-c"
        val prefsA = MobileRideDisplayPreferencesDto(
            faceStyle = MobileRideFaceStyleDto.HORIZON,
            palette = MobileRidePaletteDto.GRAPHITE_SIGNAL,
            tiles = listOf(MobileRideTelemetryTileKindDto.PACK_VOLTAGE),
            showSessionStrip = false,
            showEstimatedRange = false,
            useMetricUnits = false,
            alarmHeadroomPermille = 320u,
        )
        val prefsB = MobileRideDisplayPreferencesDto(
            faceStyle = MobileRideFaceStyleDto.HORIZON,
            palette = MobileRidePaletteDto.TRAIL_PINE,
            tiles = listOf(MobileRideTelemetryTileKindDto.MOTOR_CURRENT, MobileRideTelemetryTileKindDto.PITCH),
            showSessionStrip = true,
            showEstimatedRange = true,
            useMetricUnits = false,
            alarmHeadroomPermille = 180u,
        )
        val defaultSaved = MobileRideDisplayPreferencesDto(
            faceStyle = MobileRideFaceStyleDto.HORIZON,
            palette = MobileRidePaletteDto.SYSTEM_ADAPTIVE,
            tiles = listOf(MobileRideTelemetryTileKindDto.POWER),
            showSessionStrip = true,
            showEstimatedRange = true,
            useMetricUnits = false,
            alarmHeadroomPermille = 220u,
        )

        val setupLatch = CountDownLatch(1)
        app.rides.withDatabase({ db ->
            db.saveRideDisplayPreferences(wheelA, prefsA)
            db.saveRideDisplayPreferences(wheelB, prefsB)
            db.saveRideDisplayPreferences(RideDisplaySettingsDialog.DEFAULT_DEVICE_IDENTITY, defaultSaved)
        }) { result ->
            result.getOrThrow()
            setupLatch.countDown()
        }
        assertTrue(awaitWithMainLooper(setupLatch, 10, TimeUnit.SECONDS))

        val activityController = Robolectric.buildActivity(MainActivity::class.java).setup()
        val activity = activityController.get()
        app.bluetooth.observe(null)
        app.bluetooth.stopScan()
        ShadowLooper.idleMainLooper()
        try {
            val base = freshReplay()
            val baseSession = checkNotNull(base.session)
            val baseToken = checkNotNull(baseSession.connection.token)
            val baseIdentity = checkNotNull(baseSession.identity)

            fun presentationFor(id: String, kind: MobileVehicleKindDto, protocol: MobileProtocolFamilyDto) = base.copy(
                link = fixtureLink(baseSession.copy(
                    connection = baseSession.connection.copy(
                        token = baseToken.copy(platformIdentifier = id),
                        readiness = MobileConnectionReadinessDto.VERIFIED,
                    ),
                    identity = baseIdentity.copy(
                        protocol = protocol,
                        vehicleKind = kind,
                        vescApplication = if (protocol == MobileProtocolFamilyDto.VESC) {
                            MobileVescApplicationDiscoveryDto.REFLOAT
                        } else null,
                    ),
                )),
            )

            // 1. Connect Wheel A and wait for its saved prefs to load.
            activity.render(presentationFor(wheelA, MobileVehicleKindDto.ELECTRIC_UNICYCLE, MobileProtocolFamilyDto.BEGODE_GOTWAY))
            val ride = findRideDashboard(activity.window.decorView)
            check(awaitCondition { ride.currentDisplayPreferences() == prefsA }) {
                "Expected Wheel A prefs $prefsA, got ${ride.currentDisplayPreferences()}"
            }

            // 2. Open display settings on Wheel A via Tune, change the session strip, go back, and switch to Wheel B
            // BEFORE draining the async save/load callbacks.
            assertNull(children(ride).firstOrNull { it.tag == "ride.customize-display" })
            tagged<View>(activity.window.decorView, "navigation.${R.string.configuration}").performClick()
            ShadowLooper.idleMainLooper()
            tagged<View>(activity.window.decorView, "settings.open-ride-display").performClick()
            ShadowLooper.idleMainLooper()
            val dialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            val decor = checkNotNull(dialog.window?.decorView)
            check(awaitCondition { tagged<Switch>(decor, "ride.display.session_strip").isEnabled }) {
                "Scene preferences did not finish loading before the display settings were edited"
            }
            tagged<Switch>(decor, "ride.display.session_strip").isChecked = !prefsA.showSessionStrip
            dialog.cancel()

            // Immediately switch to Wheel B while Wheel A's async save is still in flight.
            activity.render(presentationFor(wheelB, MobileVehicleKindDto.ONEWHEEL, MobileProtocolFamilyDto.VESC))
            // Synchronous reset to Wheel B's defaults must happen immediately before Wheel B loads from SQLite.
            check(ride.currentDisplayPreferences() == mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ONEWHEEL)) {
                "Expected immediate reset to Onewheel defaults on vehicle switch, got ${ride.currentDisplayPreferences()}"
            }

            // Drain async callbacks: Wheel A's late save callback must NOT clobber Wheel B or invalidate Wheel B's load.
            check(awaitCondition { ride.currentDisplayPreferences() == prefsB }) {
                "Expected Wheel B prefs $prefsB after late Wheel A save callback, got ${ride.currentDisplayPreferences()}"
            }

            // 3. Direct RideDashboardView guard check and Rust "default" fallback on an uncustomized Wheel C.
            check(!ride.applyDisplayPreferences(prefsA, wheelA, MobileVehicleKindDto.ELECTRIC_UNICYCLE)) {
                "Stale cross-vehicle applyDisplayPreferences call should be rejected"
            }
            activity.render(presentationFor(wheelC, MobileVehicleKindDto.ELECTRIC_UNICYCLE, MobileProtocolFamilyDto.BEGODE_GOTWAY))
            check(ride.currentDisplayPreferences() == mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE)) {
                "Expected immediate default reset before async fallback load for Wheel C"
            }
            check(awaitCondition { ride.currentDisplayPreferences() == defaultSaved }) {
                "Expected Rust 'default' fallback prefs $defaultSaved for Wheel C, got ${ride.currentDisplayPreferences()}"
            }
        } finally {
            val cleanupLatch = CountDownLatch(1)
            app.rides.withDatabase({ db ->
                db.saveRideDisplayPreferences(
                    RideDisplaySettingsDialog.DEFAULT_DEVICE_IDENTITY,
                    mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )
            }) { cleanupLatch.countDown() }
            awaitWithMainLooper(cleanupLatch, 10, TimeUnit.SECONDS)
            activityController.pause().stop().destroy()
        }
    }

    @Test
    fun rideDashboardSurvivesDetachAndReattachWithoutLeakingOrCrashingTracker() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            val context = configuredContext(app, dark = true)
            val ride = RideDashboardView(context, {}, {})
            val host = android.widget.FrameLayout(context)
            activity.setContentView(host)
            controller.visible()

            val replay = freshReplay()
            host.addView(ride)
            ride.render(replay)
            layoutView(ride, 1080, 2200)
            val before = tagged<TextView>(ride, "ride.hero.speed").text.toString()
            assertFalse("Expected live speed before detach", before == context.getString(R.string.unavailable))

            // Detaching closes MobileRideCockpitTracker; re-attaching and rendering must recreate it cleanly.
            host.removeView(ride)
            host.addView(ride)
            ride.render(freshReplay())
            layoutView(ride, 1080, 2200)
            val after = tagged<TextView>(ride, "ride.hero.speed").text.toString()
            assertEquals("Re-attached RideDashboardView must preserve live speed", before, after)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun horizonOperatingStatesDriveChargingArcAndSignalRecovery() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()

            fun frame(
                operatingState: RideOperatingState,
                speedMmPerS: Int,
                footpadActive: Boolean = false,
                powerMilliwatts: Long = 0L,
                chargeMode: MobileChargeModeDto = MobileChargeModeDto.UNKNOWN,
                batteryPercent: UByte? = 84u,
                transportState: MobileConnectionTransportStateDto = MobileConnectionTransportStateDto.CONNECTED,
                readiness: MobileConnectionReadinessDto = MobileConnectionReadinessDto.VERIFIED,
            ): lol.cutout.BlePresentation {
                val base = freshReplay()
                val session = checkNotNull(base.session)
                val telemetry = checkNotNull(base.telemetry)
                val sampleMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
                return base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(
                            transport = transportState,
                            readiness = readiness,
                        ),
                        identity = checkNotNull(session.identity).copy(
                            protocol = MobileProtocolFamilyDto.VESC,
                            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
                            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                        ),
                    )),
                    telemetry = telemetry.copy(
                        atMs = MobileMonotonicMillisDto(sampleMs),
                        speedObservedAtMs = MobileMonotonicMillisDto(sampleMs),
                        speed = SpeedReading(
                            Speed(speedMmPerS),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        batteryCurrent = null,
                        batteryCurrentObservedAtMs = null,
                        power = PowerReading(
                            Power(powerMilliwatts),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        powerObservedAtMs = MobileMonotonicMillisDto(sampleMs),
                        operatingState = operatingState,
                        footpad = MobileFootpadTelemetryDto(
                            state = if (footpadActive) 3u else 0u,
                            contactState = if (footpadActive) MobileFootpadContactState.BOTH else MobileFootpadContactState.NONE,
                            adc1Milliunits = if (footpadActive) 3_100 else 0,
                            adc2Milliunits = if (footpadActive) 3_100 else 0,
                        ),
                        chargeMode = MobileChargeModeReadingDto(
                            chargeMode,
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                        batteryLevelReported = batteryPercent?.let {
                            BatteryLevelReading(
                                BatteryLevel(it),
                                MobileValueSourceDto.REPORTED,
                                MobileValueQualityDto.KNOWN,
                                MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            )
                        },
                        batteryLevelReportedObservedAtMs = batteryPercent?.let { MobileMonotonicMillisDto(sampleMs) },
                    ),
                )
            }

            ride.render(frame(RideOperatingState.RIDING, 0, footpadActive = true))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Balancing", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.GONE, tagged<View>(ride, "ride.hero.charging_arc").visibility)

            ride.render(frame(RideOperatingState.PARKED, 0, footpadActive = false))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Parked", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())

            ride.render(frame(RideOperatingState.UNKNOWN, 0, chargeMode = MobileChargeModeDto.CHARGING, batteryPercent = 84u))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Charging", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.VISIBLE, tagged<View>(ride, "ride.hero.charging_arc").visibility)
            assertTrue(tagged<View>(ride, "ride.horizon.charge.voltage").isShown)

            ride.render(frame(RideOperatingState.UNKNOWN, 0, chargeMode = MobileChargeModeDto.CHARGING, batteryPercent = 100u))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Battery full", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.VISIBLE, tagged<View>(ride, "ride.hero.charging_arc").visibility)

            ride.render(frame(RideOperatingState.UNKNOWN, 0, chargeMode = MobileChargeModeDto.NOT_CHARGING, batteryPercent = 92u))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Charging stopped", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.GONE, tagged<View>(ride, "ride.hero.charging_arc").visibility)
            assertTrue(tagged<View>(ride, "ride.horizon.charge.voltage").isShown)

            ride.render(
                frame(
                    RideOperatingState.RIDING,
                    4_500,
                    footpadActive = true,
                    powerMilliwatts = 350_000L,
                    transportState = MobileConnectionTransportStateDto.DISCONNECTED,
                    readiness = MobileConnectionReadinessDto.DISCONNECTED,
                ),
            )
            layoutView(ride, 1080, 2200)
            assertEquals("Signal lost", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.GONE, tagged<View>(ride, "ride.hero.speed.unit").visibility)
            assertEquals(View.GONE, tagged<View>(ride, "ride.hero.charging_arc").visibility)

            ride.render(frame(RideOperatingState.RIDING, 4_500, footpadActive = true, powerMilliwatts = 350_000L))
            layoutView(ride, 1080, 2200)
            assertEquals("  ·  Riding", tagged<TextView>(ride, "ride.hero.speed.state").text.toString())
            assertEquals(View.VISIBLE, tagged<View>(ride, "ride.hero.context").visibility)
            assertEquals("Signal restored", tagged<TextView>(ride, "ride.hero.context").text.toString())

            // Recovery is shared by the speed and charge heroes (#states/charge).
            ride.render(frame(RideOperatingState.UNKNOWN, 0, chargeMode = MobileChargeModeDto.CHARGING))
            layoutView(ride, 1080, 2200)
            val chargeArc = tagged<View>(ride, "ride.hero.charging_arc")
            val restored = tagged<TextView>(ride, "ride.hero.context")
            assertTrue(chargeArc.isShown)
            assertTrue("Charging must not hide Signal restored", restored.isShown)
            assertEquals("Signal restored", restored.text.toString())
            assertTrue("Recovery pill belongs below the charging arc", restored.top >= chargeArc.bottom)

        } finally {
            (ride.parent as? ViewGroup)?.removeView(ride)
            Shadows.shadowOf(Looper.getMainLooper()).idle()
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun sessionBackedPresentationRendersLiveHeadroomAndSessionPeaksFromSessionOwner() {
        val app = RuntimeEnvironment.getApplication() as CutoutApplication
        val stateLatch = CountDownLatch(1)
        var resolvedState: CutoutSessionStateHandle? = null
        app.rides.withDatabase({ app.sessionStateForNativeOwner() }) { result ->
            resolvedState = result.getOrThrow()
            stateLatch.countDown()
        }
        assertTrue(awaitWithMainLooper(stateLatch, 10, TimeUnit.SECONDS))
        val state = checkNotNull(resolvedState)

        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val context = configuredContext(app, dark = true)
        val ride = RideDashboardView(context, {}, {})
        try {
            activity.setContentView(ride)
            controller.visible()
            ride.applyDisplayPreferences(
                mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
                    showSessionStrip = true,
                    alarmHeadroomPermille = 200u,
                ),
            )

            // Transitioning from synthetic fallback to sessionBacked = true must close any duplicate tracker.
            val synthetic = freshReplay().let { base ->
                base.copy(
                    telemetry = checkNotNull(base.telemetry).copy(pwm = DutyCycle(100)),
                )
            }
            ride.render(synthetic)
            layoutView(ride, 1080, 2200)

            // Trigger and finish sessionState resolution before timed live frames so no async looper wait elapses after telemetry arrives.
            val gatt = eucReplayGatt()
            val fingerprint = gatt.single()
            org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofMillis(1_000))
            var clock = SystemClock.elapsedRealtime().toULong()
            val token = checkNotNull(state.beginConnectionAttempt("session-backed-aero", clock).token)
            state.connectionLinkEstablished(token)
            state.observeConnectionGatt(token, gatt)
            var latestSession: MobileDeviceSessionSnapshotDto? = null
            var latestTelemetry: MobileTelemetrySnapshotDto? = null
            var latestSettings: MobileSettingsDto? = null
            val session = PevSession(state, token, { clock }, {}) { snapshot, telemetry, settings ->
                latestSession = snapshot
                latestTelemetry = telemetry
                latestSettings = settings
            }
            // Drop the trailing incomplete 80/87-byte fixture frame so subsequent whole-frame pushes stay aligned.
            eucReplayInputs()
                .filter { it.kind == MobileSessionInputKindDto.NOTIFICATION }
                .dropLast(4)
                .forEach { input ->
                    session.notification(input.channel, input.bytes)
                }
            assertEquals(MobileConnectionReadinessDto.VERIFIED, latestSession?.connection?.readiness)

            ride.render(
                BlePresentation(
                    link = fixtureLink(latestSession),
                    telemetry = latestTelemetry,
                    settings = latestSettings,
                    sessionBacked = true,
                ),
            )
            assertTrue(
                "Session-backed RideDashboardView did not resolve session state",
                awaitCondition {
                    org.robolectric.util.ReflectionHelpers.getField<Any?>(ride, "sessionState") != null
                },
            )
            assertNull(org.robolectric.util.ReflectionHelpers.getField<Any?>(ride, "cockpitTracker"))

            // Feed a high-PWM peak frame (82% PWM -> 18% headroom) followed by a lower-PWM frame (20% PWM -> 80% headroom).
            org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofMillis(20))
            clock = SystemClock.elapsedRealtime().toULong()
            session.notification(fingerprint.characteristic, fingerprint.service, aeroTelemetryFrame(pwmDeciPermille = 8_200))
            org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofMillis(20))
            clock = SystemClock.elapsedRealtime().toULong()
            session.notification(fingerprint.characteristic, fingerprint.service, aeroTelemetryFrame(pwmDeciPermille = 2_000))

            assertEquals(800.toUShort(), state.deviceCockpitHeadroomTrace(clock, 2_000UL, 200u).latestHeadroomPermille)
            assertEquals(820.toUShort(), state.deviceCockpitSessionPeaks().peakPwmPermille)

            // Emit only the second frame in BlePresentation(sessionBacked = true); the 82% peak exists only in Rust's session owner.
            val sessionPresentation = BlePresentation(
                link = fixtureLink(latestSession),
                telemetry = latestTelemetry,
                settings = latestSettings,
                sessionBacked = true,
            )
            ride.render(sessionPresentation)
            val tAfterRender = SystemClock.elapsedRealtime()

            val moreToggle = tagged<View>(ride, "ride.horizon.more_readings")
            if (tagged<View>(ride, "ride.cockpit.session_strip").visibility != View.VISIBLE) {
                moreToggle.performClick()
            }
            val tAfterToggle = SystemClock.elapsedRealtime()
            layoutView(ride, 1080, 2200)

            val headroomCard = tagged<View>(ride, "euc.ride.headroom")
            val headroomTexts = children(headroomCard).filterIsInstance<TextView>().map { it.text.toString() }.toList()
            val resolvedHandle = org.robolectric.util.ReflectionHelpers.getField<CutoutSessionStateHandle?>(ride, "sessionState")
            assertTrue(
                "Expected live 80% headroom from session-backed trace, got=$headroomTexts " +
                    "opProj=${org.robolectric.util.ReflectionHelpers.getField<Any?>(ride, "lastOperatingProjection")} " +
                    "handleTrace=${resolvedHandle?.deviceCockpitHeadroomTrace(SystemClock.elapsedRealtime().toULong(), 2_000UL, 200u)} " +
                    "atMs=${latestTelemetry?.atMs?.milliseconds} tRender=$tAfterRender tToggle=$tAfterToggle now=${SystemClock.elapsedRealtime()}",
                hasText(headroomCard, "80%"),
            )
            val strip = tagged<View>(ride, "ride.cockpit.session_strip")
            assertEquals(View.VISIBLE, strip.visibility)
            assertTrue("Expected session peak PWM 82% from CutoutSessionStateHandle", hasText(strip, "82%"))

            ride.renderRecording(null)
            layoutView(ride, 1080, 2200)
            assertTrue("Expected renderRecording to preserve 82% session peak from Rust", hasText(strip, "82%"))

            // Clearing Rust's session cockpit state clears the session strip and trace-backed headroom immediately.
            state.resetDeviceCockpit()
            ride.render(sessionPresentation.copy(telemetry = latestTelemetry?.copy(pwm = null)))
            layoutView(ride, 1080, 2200)
            assertFalse("Resetting device cockpit must clear session peak PWM", hasText(strip, "82%"))
            assertTrue("Resetting device cockpit must clear trace headroom when PWM is absent", hasText(headroomCard, "--"))
        } finally {
            state.disconnectConnectionAttempt()
            controller.pause().stop().destroy()
        }
    }

    private fun aeroTelemetryFrame(pwmDeciPermille: Int): ByteArray {
        val hex = (
            "dc5a5c492a6a000000000000ab41001700000d1b" +
                "007d00000226021ca8f607801b0a000080c80000" +
                "808080808080000003f8ffffffffff3211ffae09" +
                "760dfe0195000000000002000242d923fb"
            )
        val bytes = ByteArray(hex.length / 2) { index ->
            hex.substring(index * 2, index * 2 + 2).toInt(16).toByte()
        }
        bytes[34] = ((pwmDeciPermille shr 8) and 0xff).toByte()
        bytes[35] = (pwmDeciPermille and 0xff).toByte()
        val crc = CRC32().apply { update(bytes, 0, 73) }.value
        bytes[73] = ((crc shr 24) and 0xff).toByte()
        bytes[74] = ((crc shr 16) and 0xff).toByte()
        bytes[75] = ((crc shr 8) and 0xff).toByte()
        bytes[76] = (crc and 0xff).toByte()
        return bytes
    }

    private fun awaitCondition(predicate: () -> Boolean): Boolean {
        val deadlineNanos = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        val mainLooper = Shadows.shadowOf(Looper.getMainLooper())
        val pause = CountDownLatch(1)
        while (!predicate() && System.nanoTime() < deadlineNanos) {
            mainLooper.idle()
            if (predicate()) return true
            val remaining = deadlineNanos - System.nanoTime()
            if (remaining > 0L) {
                pause.await(minOf(TimeUnit.MILLISECONDS.toNanos(5), remaining), TimeUnit.NANOSECONDS)
            }
        }
        mainLooper.idle()
        return predicate()
    }

    private fun findRideDashboard(root: View): RideDashboardView =
        children(root).filterIsInstance<RideDashboardView>().first()

    private fun freshReplay() = productionReplayPresentation().let { replay ->
        val now = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val session = checkNotNull(replay.session)
        replay.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
            )),
            telemetry = checkNotNull(replay.telemetry).copy(
                atMs = MobileMonotonicMillisDto(now),
                speedObservedAtMs = MobileMonotonicMillisDto(now),
                pwm = DutyCycle(320),
                operatingState = RideOperatingState.RIDING,
            ),
        )
    }

    private fun configuredContext(context: Context, dark: Boolean): Context {
        val config = Configuration(context.resources.configuration)
        config.uiMode = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
            (if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO)
        return context.createConfigurationContext(config)
    }

    private fun layoutView(view: View, width: Int, height: Int) {
        view.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, width, height)
        view.viewTreeObserver.dispatchOnPreDraw()
    }

    private fun drawToBitmap(view: View, width: Int, height: Int): Bitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        view.draw(canvas)
        return bitmap
    }

    private fun countNonBackgroundPixels(bitmap: Bitmap, bg: Int): Int {
        var count = 0
        for (y in 0 until bitmap.height step 6) {
            for (x in 0 until bitmap.width step 6) {
                if (bitmap.getPixel(x, y) != bg) count++
            }
        }
        return count
    }

    private fun bitmapPixelSignature(bitmap: Bitmap): Int {
        var hash = 17
        for (y in 0 until bitmap.height step 24) {
            for (x in 0 until bitmap.width step 24) {
                hash = hash * 31 + bitmap.getPixel(x, y)
            }
        }
        return hash
    }

    private fun hasText(root: View, expected: String): Boolean =
        children(root).filterIsInstance<TextView>().any { it.text.toString() == expected }

    private fun children(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(children(view.getChildAt(index)))
    }

    private inline fun <reified T : View> tagged(root: View, tag: String): T =
        children(root).firstOrNull { it.tag == tag } as? T ?: error("Missing ${T::class.java.simpleName} tagged $tag")

}
