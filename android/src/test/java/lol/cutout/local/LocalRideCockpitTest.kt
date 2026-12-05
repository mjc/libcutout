package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.HeadroomCockpitView
import lol.cutout.R
import lol.cutout.RideCockpitPalette
import lol.cutout.RideDashboardView
import lol.cutout.RideDisplaySettingsDialog
import lol.cutout.SetupPanel
import lol.cutout.ffitest.productionReplayPresentation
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
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.DutyCycle
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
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
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.VoltageDelta
import uniffi.cutout_mobile_ffi.VoltageDeltaReading
import uniffi.cutout_mobile_ffi.mobileAllRideTelemetryTiles
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideCockpitTest {

    @Test
    fun allFiveFaceStylesAndAllThreePalettesRenderCleanlyInDarkAndDaylight() {
        val app = RuntimeEnvironment.getApplication()
        val base = freshReplay()
        val renderedHashes = mutableSetOf<Int>()

        for (dark in listOf(false, true)) {
            val controller = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = controller.get()
            try {
                val context = configuredContext(app, dark)
                val ride = RideDashboardView(context, {}, {}, onOpenDisplaySettings = {})
                activity.setContentView(ride)
                controller.visible()

                for (palette in MobileRidePaletteDto.entries) {
                    val resolved = RideCockpitPalette.resolve(palette, dark)
                    check(resolved.canvas != resolved.ink) { "Palette $palette/$dark lacked canvas/ink contrast" }

                    for (face in MobileRideFaceStyleDto.entries) {
                        val prefs = mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
                            faceStyle = face,
                            palette = palette,
                            showSessionStrip = true,
                            showEnvelopeRibbon = true,
                            alarmHeadroomPermille = 200u,
                        )
                        ride.applyDisplayPreferences(prefs)
                        ride.render(base)

                        val density = context.resources.displayMetrics.density
                        val w = (393 * density).toInt()
                        val h = (852 * density).toInt()
                        layoutView(ride, w, h)

                        val headroomView = tagged<HeadroomCockpitView>(ride, "euc.ride.headroom")
                        check(headroomView.width > 0 && headroomView.height > 0) {
                            "$face/$palette/$dark measured empty bounds"
                        }
                        val bitmap = drawToBitmap(ride, w, h)
                        try {
                            val nonBg = countNonBackgroundPixels(bitmap, resolved.canvas)
                            check(nonBg > 500) { "$face/$palette/$dark rendered too few foreground pixels ($nonBg)" }
                            renderedHashes += bitmapPixelSignature(bitmap)
                        } finally {
                            bitmap.recycle()
                        }
                    }
                }
            } finally {
                controller.pause().stop().destroy()
            }
        }
        check(renderedHashes.size >= 10) { "Expected distinct rendered face/palette bitmaps, got ${renderedHashes.size}" }
    }

    @Test
    fun staleTelemetryClearsLiveSpeedAndHeadroomToTelemetryLost() {
        val app = RuntimeEnvironment.getApplication()
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            val context = configuredContext(app, dark = true)
            val ride = RideDashboardView(context, {}, {})
            activity.setContentView(ride)
            controller.visible()

            val t0 = SystemClock.elapsedRealtime().toULong()
            val fresh = productionReplayPresentation().let { replay ->
                val session = checkNotNull(replay.session)
                replay.copy(
                    session = session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    ),
                    telemetry = checkNotNull(replay.telemetry).copy(
                        atMs = MobileMonotonicMillisDto(t0),
                        speedObservedAtMs = MobileMonotonicMillisDto(t0),
                        speed = SpeedReading(
                            Speed(12_000),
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
            val headroom = tagged<HeadroomCockpitView>(ride, "euc.ride.headroom")
            check(speed.text.toString() != context.getString(R.string.unavailable)) {
                "Fresh telemetry should show live speed"
            }
            check(headroom.contentDescription.toString().contains("65%")) {
                "Fresh telemetry headroom should report 65%, was ${headroom.contentDescription}"
            }

            // Advance monotonic clock past the 2-second freshness window.
            org.robolectric.shadows.ShadowSystemClock.advanceBy(Duration.ofMillis(3_500))

            ride.render(fresh)
            layoutView(ride, 1080, 2200)

            check(speed.text.toString() == CutoutUi(context).label("ride.hero.value.unavailable")) {
                "Stale telemetry did not clear speed readout, got ${speed.text}"
            }
            val lostText = context.getString(R.string.ride_cockpit_telemetry_lost)
            check(headroom.contentDescription.toString().contains(lostText)) {
                "Stale headroom did not expose '$lostText', got ${headroom.contentDescription}"
            }

            // Verify mechanical counter also switches to Telemetry lost cleanly without green bars.
            ride.applyDisplayPreferences(
                ride.currentDisplayPreferences().copy(faceStyle = MobileRideFaceStyleDto.MECHANICAL_COUNTER),
            )
            layoutView(ride, 1080, 2200)
            check(headroom.contentDescription.toString().contains(lostText))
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
                session = session.copy(
                    connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                ),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(t0),
                    speedObservedAtMs = MobileMonotonicMillisDto(t0),
                    speed = SpeedReading(
                        Speed(13_411),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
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
                faceStyle = MobileRideFaceStyleDto.FUSED,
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
                showEnvelopeRibbon = true,
                alarmHeadroomPermille = 250u,
            )
            ride.applyDisplayPreferences(customPrefs)
            ride.render(presentation)
            layoutView(ride, 1080, 2200)

            val strip = tagged<View>(ride, "ride.cockpit.session_strip")
            check(strip.visibility == View.VISIBLE) { "Session strip should be visible when enabled" }
            check(hasText(strip, "90%")) { "Session strip should show peak PWM 90%" }

            val deck = tagged<View>(ride, "ride.cockpit.tile_deck")
            check(deck.visibility == View.VISIBLE) { "Tile deck should be visible when tiles are configured" }
            check(tagged<TextView>(deck, "ride.metric.tile.cell_spread").text.toString() == "18 mV")
            check(tagged<TextView>(deck, "ride.metric.tile.motor_current").text.toString() == "42.5 A")
            check(tagged<TextView>(deck, "ride.metric.tile.pitch").text.toString() == "2.5°")
            check(tagged<TextView>(deck, "ride.metric.tile.roll").text.toString() == "-1.2°")
            check(tagged<TextView>(deck, "ride.metric.tile.gps_speed").text.toString().startsWith("20.0"))

            val warningBanner = tagged<View>(ride, "ride.cockpit.warning")
            check(warningBanner.visibility == View.VISIBLE) { "Low headroom should activate warning banner" }
            check(warningBanner.accessibilityLiveRegion == View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE)
            check(hasText(warningBanner, CutoutUi(context).label("euc.warning.reduce_acceleration")))

            // Toggle session strip off and clear tiles
            ride.applyDisplayPreferences(customPrefs.copy(showSessionStrip = false, tiles = emptyList()))
            layoutView(ride, 1080, 2200)
            check(strip.visibility == View.GONE) { "Session strip did not hide when toggled off" }
            check(deck.visibility == View.GONE) { "Tile deck did not hide when tiles were cleared" }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun rideDisplayPreferencesRoundTripThroughRustDatabaseAndDialogAndSetupPanel() {
        val app = RuntimeEnvironment.getApplication() as CutoutApplication
        val deviceId = "cockpit-roundtrip-wheel"
        val custom = MobileRideDisplayPreferencesDto(
            faceStyle = MobileRideFaceStyleDto.ROAD_SIGN,
            palette = MobileRidePaletteDto.GRAPHITE_SIGNAL,
            tiles = listOf(
                MobileRideTelemetryTileKindDto.CELL_SPREAD,
                MobileRideTelemetryTileKindDto.PACK_VOLTAGE,
                MobileRideTelemetryTileKindDto.POWER,
            ),
            showSessionStrip = false,
            showEnvelopeRibbon = false,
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
        check(awaitWithMainLooper(dbLatch)) { "Timed out waiting for RideDisplayPreferences database round-trip" }
        check(loaded == custom) { "Persisted preferences mismatch: expected $custom, got $loaded" }

        // Exercise RideDisplaySettingsDialog + SetupPanel entry point
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        try {
            var setupOpened = 0
            val setup = SetupPanel(
                activity,
                app,
                onMusic = {},
                onCaptures = {},
                onLocation = {},
                onNotifications = {},
                onOpenUrl = {},
                onRideDisplay = { setupOpened++ },
            )
            activity.setContentView(setup)
            tagged<View>(setup, "setup.ride-display").performClick()
            check(setupOpened == 1) { "SetupPanel did not trigger Ride display customization" }

            var savedFromDialog: MobileRideDisplayPreferencesDto? = null
            val saveLatch = CountDownLatch(1)
            val dialog = RideDisplaySettingsDialog.show(
                context = activity,
                app = app,
                deviceIdentity = deviceId,
                vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                initialPreferences = custom,
                onPreferencesSaved = { prefs ->
                    savedFromDialog = prefs
                    saveLatch.countDown()
                },
            )

            ShadowLooper.idleMainLooper()
            val decor = checkNotNull(dialog.window?.decorView)
            tagged<View>(decor, "ride.display.face.mechanical_counter").performClick()
            tagged<View>(decor, "ride.display.palette.trail_pine").performClick()
            tagged<SeekBar>(decor, "ride.display.alarm_seekbar").progress = 10 // 15% = 150 permille
            tagged<Switch>(decor, "ride.display.session_strip").isChecked = true
            val motorTempCheck = tagged<CheckBox>(decor, "ride.display.tile.motor_temperature")
            motorTempCheck.isChecked = true
            dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).performClick()

            check(awaitWithMainLooper(saveLatch)) { "Timed out waiting for dialog save" }
            val expectedAfterSave = custom.copy(
                faceStyle = MobileRideFaceStyleDto.MECHANICAL_COUNTER,
                palette = MobileRidePaletteDto.TRAIL_PINE,
                alarmHeadroomPermille = 150u,
                showSessionStrip = true,
                tiles = custom.tiles + MobileRideTelemetryTileKindDto.MOTOR_TEMPERATURE,
            )
            check(savedFromDialog == expectedAfterSave) {
                "Dialog save produced $savedFromDialog, expected $expectedAfterSave"
            }

            // Re-read from SQLite to confirm persistence
            val verifyLatch = CountDownLatch(1)
            var reloaded: MobileRideDisplayPreferencesDto? = null
            app.rides.withDatabase({ db ->
                db.rideDisplayPreferences(deviceId, MobileVehicleKindDto.ELECTRIC_UNICYCLE)
            }) { result ->
                reloaded = result.getOrThrow()
                verifyLatch.countDown()
            }
            check(awaitWithMainLooper(verifyLatch))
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
        try {
            val context = configuredContext(app, dark = true)
            val ride = RideDashboardView(context, {}, {})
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
                    session = refloatSession,
                    telemetry = checkNotNull(replay.telemetry).copy(
                        atMs = MobileMonotonicMillisDto(at),
                        speedObservedAtMs = MobileMonotonicMillisDto(at),
                        pwm = DutyCycle(pwm.toShort()),
                        operatingState = RideOperatingState.RIDING,
                        vescOperatingMode = MobileVescRideOperatingModeDto.NORMAL,
                        vescWarning = if (at == tNow) MobileVescRideWarningDto.DUTY_PUSHBACK else MobileVescRideWarningDto.NONE,
                        vescStopReason = MobileVescRideStopReasonDto.NONE,
                        footpad = MobileFootpadTelemetryDto(1u, MobileFootpadContactState.BOTH, null, null),
                    ),
                )
                ride.render(p)
            }

            layoutView(ride, 1080, 2200)
            val footpad = tagged<TextView>(ride, "vesc.ride.footpad")
            check(footpad.text.toString() == CutoutUi(context).label("footpad.contact.both"))
            val warning = tagged<View>(ride, "ride.cockpit.warning")
            check(warning.visibility == View.VISIBLE)
            check(hasText(warning, CutoutUi(context).label("vesc.warning.duty_pushback")))

            for (face in listOf(MobileRideFaceStyleDto.FUSED, MobileRideFaceStyleDto.TRAIL_MAP)) {
                ride.applyDisplayPreferences(ride.currentDisplayPreferences().copy(faceStyle = face))
                layoutView(ride, 1080, 2200)
                val bitmap = drawToBitmap(ride, 1080, 2200)
                try {
                    check(countNonBackgroundPixels(bitmap, RideCockpitPalette.resolve(MobileRidePaletteDto.TRAIL_PINE, true).canvas) > 500)
                } finally {
                    bitmap.recycle()
                }
            }
        } finally {
            controller.pause().stop().destroy()
        }
    }

    private fun freshReplay() = productionReplayPresentation().let { replay ->
        val now = SystemClock.elapsedRealtime().toULong()
        val session = checkNotNull(replay.session)
        replay.copy(
            session = session.copy(
                connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
            ),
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

    private fun awaitWithMainLooper(latch: CountDownLatch): Boolean {
        val deadline = System.currentTimeMillis() + 10_000L
        while (latch.count > 0 && System.currentTimeMillis() < deadline) {
            ShadowLooper.idleMainLooper(10, TimeUnit.MILLISECONDS)
            Thread.sleep(10)
        }
        return latch.count == 0L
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
