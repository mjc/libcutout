package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import lol.cutout.ffitest.hasFootpadRidge
import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Insets
import android.view.View
import android.view.WindowInsets
import lol.cutout.BlePresentation
import lol.cutout.DevicePickerPanel
import lol.cutout.NearbyPev
import lol.cutout.RideDashboardView
import lol.cutout.SettingsPanel
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.R
import lol.cutout.ffitest.productionReplayPresentation
import lol.cutout.wireBytes
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Robolectric
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.DiscoveryServiceUuid
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainContextDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainSourceDto
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainTargetDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.mobileDiscoveryCandidateFromAdvertisement
import java.io.File
import java.util.UUID

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class NativeProductionSurfaceScreenshotTest {
    @Test
    @Config(qualifiers = "w390dp-h814dp-night-xhdpi")
    fun rendersConnectedRideWithProductionNavigation() {
        val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
        val activity = controller.get()
        fun stampTelemetry(
            snapshot: uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto,
            ts: uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto,
        ): uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto = snapshot.copy(
            atMs = ts,
            speedObservedAtMs = snapshot.speed?.let { ts },
            batteryCurrentObservedAtMs = snapshot.batteryCurrent?.let { ts },
            voltageObservedAtMs = snapshot.voltage?.let { ts },
            pwmObservedAtMs = snapshot.pwm?.let { ts },
            ebikeAssistLevelObservedAtMs = snapshot.ebikeAssistLevel?.let { ts },
            powerObservedAtMs = snapshot.power?.let { ts },
            controllerTemperatureObservedAtMs = snapshot.controllerTemperature?.let { ts },
            motorTemperatureObservedAtMs = snapshot.motorTemperature?.let { ts },
            batteryTemperatureObservedAtMs = snapshot.batteryTemperature?.let { ts },
            footpadContactObservedAtMs = snapshot.footpad?.contactState?.let { ts },
            footpadAdc1ObservedAtMs = snapshot.footpad?.adc1Milliunits?.let { ts },
            footpadAdc2ObservedAtMs = snapshot.footpad?.adc2Milliunits?.let { ts },
            batteryLevelReportedObservedAtMs = snapshot.batteryLevelReported?.let { ts },
            batteryLevelEstimatedObservedAtMs = snapshot.batteryLevelEstimated?.let { ts },
        )
        fun nowTs(): uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto =
            uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto(
                android.os.SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong(),
            )
        try {
            (activity.application as CutoutApplication).bluetooth.observe(null)
            (activity.application as CutoutApplication).bluetooth.stopScan()
            val initialReplay = productionReplayPresentation()
            val initialTelemetry = checkNotNull(initialReplay.telemetry)
            activity.render(initialReplay.copy(telemetry = stampTelemetry(initialTelemetry, nowTs())))
            val navigation = descendants(activity.window.decorView).single {
                it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.ride)
            }
            check(navigation.performClick())
            // horizon-drive.html#states has a 722dp face, a 66dp navigation row
            // including its divider, and 26dp reserved for the system gesture area.
            val density = activity.resources.displayMetrics.density
            val bars = WindowInsets.Builder()
                .setInsets(WindowInsets.Type.navigationBars(), Insets.of(0, 0, 0, (26 * density).toInt()))
                .build()
            activity.findViewById<View>(android.R.id.content).dispatchApplyWindowInsets(bars)
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-dark", widthDp = 390, heightDp = 814)

            val baseReplay = productionReplayPresentation()
            val baseSession = checkNotNull(baseReplay.session)
            val baseTelemetry = checkNotNull(baseReplay.telemetry)
            val onewheelToken = uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto(
                platformIdentifier = "onewheel-ui-fixture",
                generation = 2UL,
            )
            val onewheelIdentity = checkNotNull(baseSession.identity).copy(
                protocol = MobileProtocolFamilyDto.VESC,
                vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
                classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
                vescApplicationQuery = uniffi.cutout_mobile_ffi.MobileVescApplicationQueryStateDto.Resolved,
                model = "Onewheel",
            )
            val onewheelSession = baseSession.copy(
                connection = baseSession.connection.copy(
                    generation = onewheelToken.generation,
                    token = onewheelToken,
                    readiness = uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto.VERIFIED,
                ),
                identity = onewheelIdentity,
            )
            val onewheelSpeed = uniffi.cutout_mobile_ffi.SpeedReading(
                Speed(7_510),
                MobileValueSourceDto.REPORTED,
                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )
            val onewheelPadRide = uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto(
                state = 0x03u,
                contactState = uniffi.cutout_mobile_ffi.MobileFootpadContactState.BOTH,
                adc1Milliunits = 2_880,
                adc2Milliunits = 1_680,
                adc1ScaleMaxMilliunits = 3_300u.toUShort(),
                adc2ScaleMaxMilliunits = 3_300u.toUShort(),
            )
            val riding = baseTelemetry.copy(
                speed = onewheelSpeed,
                pwm = uniffi.cutout_mobile_ffi.DutyCycle(570),
                operatingState = RideOperatingState.RIDING,
                chargeMode = null,
                voltage = uniffi.cutout_mobile_ffi.VoltageReading(
                    Voltage(80_000),
                    MobileValueSourceDto.REPORTED,
                    uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                    uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryCurrent = uniffi.cutout_mobile_ffi.BatteryCurrentReading(
                    uniffi.cutout_mobile_ffi.BatteryCurrent.CurrentOut(8_500u),
                    MobileValueSourceDto.REPORTED,
                    uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                    uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                power = uniffi.cutout_mobile_ffi.PowerReading(
                    uniffi.cutout_mobile_ffi.Power(680_000),
                    MobileValueSourceDto.REPORTED,
                    uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                    uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                powerDomain = uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto.BATTERY_PACK,
                batteryLevelReported = uniffi.cutout_mobile_ffi.BatteryLevelReading(
                    uniffi.cutout_mobile_ffi.BatteryLevel(65u),
                    MobileValueSourceDto.REPORTED,
                    uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                    uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryLevelEstimated = null,
                tripDistance = uniffi.cutout_mobile_ffi.DistanceReading(
                    uniffi.cutout_mobile_ffi.Distance(23_818_000UL),
                    MobileValueSourceDto.REPORTED,
                    uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                    uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                packCapacityWh = 400u,
                footpad = onewheelPadRide,
            )
            // The live Onewheel panel shows rolling consumption alongside instantaneous watts.
            // Ride 270 m at 80 V and 3.8 A, then draw 8.5 A at the capture instant.
            val cruise = riding.copy(
                power = checkNotNull(riding.power).copy(value = uniffi.cutout_mobile_ffi.Power(304_000)),
                batteryCurrent = checkNotNull(riding.batteryCurrent).copy(
                    value = uniffi.cutout_mobile_ffi.BatteryCurrent.CurrentOut(3_800u),
                ),
            )
            repeat(36) {
                activity.render(baseReplay.copy(link = fixtureLink(onewheelSession, baseReplay.link), telemetry = stampTelemetry(cruise, nowTs())))
                org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofSeconds(1))
            }
            activity.render(baseReplay.copy(link = fixtureLink(onewheelSession, baseReplay.link), telemetry = stampTelemetry(riding, nowTs())))
            val root = activity.window.decorView
            fun metric(name: String) = checkNotNull(root.findViewWithTag<android.widget.TextView>("ride.horizon.metric.$name")).text.toString()
            check(metric("efficiency") == "18.4") { "Expected 18.4, rendered ${metric("efficiency")}" }
            check(metric("range") == "14" && metric("range.unit") == "mi")
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-onewheel", widthDp = 390, heightDp = 814)
            val face = descendants(root).filterIsInstance<RideDashboardView>().single { it.isShown }
            check(face.height == (722 * density).toInt()) {
                "Ride viewport height was ${face.height / density}dp with the reference navigation inset"
            }

            val chargePadClear = uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto(
                state = 0x00u,
                contactState = uniffi.cutout_mobile_ffi.MobileFootpadContactState.NONE,
                adc1Milliunits = 0,
                adc2Milliunits = 0,
                adc1ScaleMaxMilliunits = 3_300u.toUShort(),
                adc2ScaleMaxMilliunits = 3_300u.toUShort(),
            )
            val chargeTs = nowTs()
            activity.render(
                baseReplay.copy(
                    link = fixtureLink(onewheelSession, baseReplay.link),
                    telemetry = stampTelemetry(
                        baseTelemetry.copy(
                            speed = uniffi.cutout_mobile_ffi.SpeedReading(
                                Speed(0),
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            pwm = uniffi.cutout_mobile_ffi.DutyCycle(0),
                            chargeMode = uniffi.cutout_mobile_ffi.MobileChargeModeReadingDto(
                                uniffi.cutout_mobile_ffi.MobileChargeModeDto.CHARGING,
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            operatingState = RideOperatingState.CHARGING,
                            batteryLevelReported = uniffi.cutout_mobile_ffi.BatteryLevelReading(
                                uniffi.cutout_mobile_ffi.BatteryLevel(100u),
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            batteryLevelEstimated = null,
                            voltage = uniffi.cutout_mobile_ffi.VoltageReading(
                                Voltage(83_900),
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            batteryCurrent = uniffi.cutout_mobile_ffi.BatteryCurrentReading(
                                uniffi.cutout_mobile_ffi.BatteryCurrent.Zero,
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            power = uniffi.cutout_mobile_ffi.PowerReading(
                                uniffi.cutout_mobile_ffi.Power(0),
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            powerDomain = uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto.BATTERY_PACK,
                            tripDistance = uniffi.cutout_mobile_ffi.DistanceReading(
                                uniffi.cutout_mobile_ffi.Distance(23_818_000UL),
                                MobileValueSourceDto.REPORTED,
                                uniffi.cutout_mobile_ffi.MobileValueQualityDto.KNOWN,
                                uniffi.cutout_mobile_ffi.MobileVerificationStatusDto.HARDWARE_VERIFIED,
                            ),
                            footpad = chargePadClear,
                        ),
                        chargeTs,
                    ),
                ),
            )
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-charge", widthDp = 390, heightDp = 814)

            val tune = descendants(activity.window.decorView).single {
                it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.configuration)
            }
            check(tune.performClick())
            NativeSurfaceCapture.save(activity.window.decorView, "app-settings-dark", widthDp = 390, heightDp = 814)

            check(navigation.performClick())
            val replay = productionReplayPresentation()
            val session = checkNotNull(replay.session)
            val telemetry = checkNotNull(replay.telemetry)
            val eucSession = session.copy(
                connection = session.connection.copy(
                    generation = 3UL,
                    token = uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto(
                        platformIdentifier = "ui-replay",
                        generation = 3UL,
                    ),
                    readiness = uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto.VERIFIED,
                ),
            )
            val pushTs = nowTs()
            activity.render(
                replay.copy(
                    link = fixtureLink(eucSession, replay.link),
                    telemetry = stampTelemetry(
                        telemetry.copy(
                            pwm = uniffi.cutout_mobile_ffi.DutyCycle(740),
                            operatingState = uniffi.cutout_mobile_ffi.RideOperatingState.RIDING,
                        ),
                        pushTs,
                    ),
                ),
            )
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-push", widthDp = 390, heightDp = 814)
            val alarmTs = nowTs()
            activity.render(
                replay.copy(
                    link = fixtureLink(eucSession, replay.link),
                    telemetry = stampTelemetry(
                        telemetry.copy(
                            pwm = uniffi.cutout_mobile_ffi.DutyCycle(890),
                            operatingState = uniffi.cutout_mobile_ffi.RideOperatingState.RIDING,
                        ),
                        alarmTs,
                    ),
                ),
            )
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-alarm", widthDp = 390, heightDp = 814)
            // Advance past both the 2s telemetry freshness window and the 5s power-flow window.
            org.robolectric.shadows.ShadowSystemClock.advanceBy(java.time.Duration.ofMillis(5_500))
            val oldTs = uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto(
                (android.os.SystemClock.elapsedRealtime() - 5_500L).coerceAtLeast(0L).toULong(),
            )
            activity.render(
                replay.copy(
                    link = fixtureLink(eucSession, replay.link),
                    telemetry = stampTelemetry(
                        telemetry.copy(
                            pwm = uniffi.cutout_mobile_ffi.DutyCycle(890),
                            operatingState = uniffi.cutout_mobile_ffi.RideOperatingState.RIDING,
                        ),
                        oldTs,
                    ),
                ),
            )
            NativeSurfaceCapture.save(activity.window.decorView, "app-ride-stale", widthDp = 390, heightDp = 814)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun rendersPickerRideAndSettingsInLightAndDark() {
        val app = RuntimeEnvironment.getApplication()
        val replay = productionReplayPresentation()
        val settings = checkNotNull(replay.settings) { "Rust replay did not produce settings" }
        val devices = listOf(
            device("nordic-ui-fixture", "VESC", "6e400001-b5a3-f393-e0a9-e50e24dcca9e"),
            device("ffe0-ui-fixture", "Wheel", "0000ffe0-0000-1000-8000-00805f9b34fb"),
        )

        for (dark in listOf(false, true)) {
            val controller = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = controller.get()
            try {
                val context = configuredContext(app, dark)
                val panel = DevicePickerPanel(context, {}, {}, {})
                panel.render(BlePresentation(devices = devices), permitted = true, enabled = true, hasScanned = true)
                activity.setContentView(panel)
                controller.visible()
                NativeSurfaceCapture.save(panel, "picker-${mode(dark)}")

                val ride = RideDashboardView(context, {}, {})
                ride.render(replay)
                activity.setContentView(ride)
                NativeSurfaceCapture.save(ride, "ride-${mode(dark)}")

                val configuration = SettingsPanel(context, "surface-fixture-owner") { _, _, _, _ -> }
                configuration.render(settings)
                activity.setContentView(configuration)
                NativeSurfaceCapture.save(configuration, "settings-${mode(dark)}")
            } finally {
                controller.pause().stop().destroy()
            }
        }
    }

    @Test
    @Config(qualifiers = "w393dp-h852dp-night-xhdpi")
    fun rendersMoreAndPackWithoutReplacingLiveReadingRows() {
        val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
        val activity = controller.get()
        try {
            (activity.application as CutoutApplication).bluetooth.observe(null)
            (activity.application as CutoutApplication).bluetooth.stopScan()
            val replay = productionReplayPresentation()
            activity.render(replay)
            fun open(label: Int) = descendants(activity.window.decorView).single {
                it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(label)
            }.performClick()
            check(open(R.string.more))
            NativeSurfaceCapture.save(activity.window.decorView, "app-more-dark")
            check(open(R.string.configuration))
            check(checkNotNull(activity.window.decorView.findViewWithTag<View>("settings.open-pack")).performClick())
            val tag = "pack.metric.${activity.getString(R.string.voltage)}"
            val voltage = checkNotNull(activity.window.decorView.findViewWithTag<android.widget.TextView>(tag))
            val text = voltage.text.toString()
            check(text != "—")
            activity.render(replay.copy())
            check(activity.window.decorView.findViewWithTag<android.widget.TextView>(tag) === voltage) {
                "Live pack updates must retain the visible reading instead of rebuilding the page"
            }
            check(voltage.text.toString() == text)
            NativeSurfaceCapture.save(activity.window.decorView, "app-pack-dark")
        } finally {
            controller.pause().stop().destroy()
        }
    }

    /** DTO-shaped host presentation captures; these do not exercise Bluetooth or vehicle detection. */
    @Test
    @Config(qualifiers = "w430dp-h932dp-xhdpi")
    fun rendersStandardVescRideAtApprovedViewportInLightDarkAndLargeText() {
        val app = RuntimeEnvironment.getApplication()
        val replay = productionReplayPresentation()
        for (dark in listOf(false, true)) {
            for (fontScale in listOf(1f, 2f)) {
                val controller = Robolectric.buildActivity(Activity::class.java).setup()
                val activity = controller.get()
                try {
                    val context = configuredContext(app, dark, fontScale)
                    val ride = RideDashboardView(context, {}, {})
                    activity.setContentView(ride)
                    controller.visible()
                    for (knownSpeed in listOf(false, true)) {
                        val presentation = standardVescPresentationFixture(replay, knownSpeed)
                        ride.render(presentation)
                        val state = if (knownSpeed) "known-speed" else "missing-geometry"
                        val textSize = if (fontScale >= 1.5f) "large-text" else "standard-text"
                        NativeSurfaceCapture.save(ride,
                            "host-standard-vesc-ride-$state-${mode(dark)}-$textSize",
                            widthDp = 430, heightDp = 932)
                        val speed = checkNotNull(ride.findViewWithTag<android.widget.TextView>("ride.hero.speed"))
                        check((speed.text.toString() != context.getString(R.string.unavailable)) == knownSpeed) {
                            "$state capture did not display the intended speed availability"
                        }
                        check((presentation.telemetry?.vescDrivetrainContext != null) == knownSpeed)
                        val energy = ride.currentDetailsSnapshot().first { it.label ==
                            lol.cutout.CutoutUi(context).label("vesc.metric.pack_voltage") }.value
                        check(energy.endsWith(" V")) { "Standard Ride did not retain its pack-voltage detail" }
                        check(ride.findViewWithTag<View>("ride.horizon.more_readings") != null)
                        check(!hasFootpadRidge(ride) && descendants(ride).none {
                            it.tag == "euc.ride.headroom" || it.tag == "ride.metric.board_angle" ||
                            it.tag == "ride.accessible.metric.board_angle" || it.tag == "ride.accessible.metric.headroom" }) {
                            "A standard VESC host capture included balance-board instruments"
                        }
                    }
                } finally {
                    controller.pause().stop().destroy()
                }
            }
        }
    }

    /** Copy exported DTO shapes, with explicit standard application/class and local geometry. */
    private fun standardVescPresentationFixture(replay: BlePresentation, knownSpeed: Boolean): BlePresentation {
        val session = checkNotNull(replay.session)
        val telemetry = checkNotNull(replay.telemetry)
        // Same 90 mm / 7 pole-pair / 2.5 reduction example as the Rust drivetrain tests.
        val geometry = if (knownSpeed) MobileVescDrivetrainContextDto(
            target = MobileVescDrivetrainTargetDto.Local,
            connectionAttempt = checkNotNull(session.connection.token), revision = 1UL,
            source = MobileVescDrivetrainSourceDto.USER_CONFIGURED,
            wheelDiameterMicrometres = 90_000u, wheelCircumferenceMm = 283UL,
            motorPolePairs = 7u, motorToWheelRatioMilli = 2_500u,
        ) else null
        return replay.copy(link = fixtureLink(session.copy(identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC, vehicleKind = MobileVehicleKindDto.ESKATE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT, vescApplicationQuery = null, model = null))),
            telemetry = telemetry.copy(
                speed = if (knownSpeed) checkNotNull(telemetry.speed).copy(value = Speed(10_000),
                    source = MobileValueSourceDto.CALCULATED) else null,
                speedObservedAtMs = if (knownSpeed) telemetry.speedObservedAtMs else null,
                vescDrivetrainContext = geometry,
                operatingState = if (knownSpeed) RideOperatingState.RIDING else RideOperatingState.PARKED,
                voltage = checkNotNull(telemetry.voltage).copy(value = Voltage(50_400)),
                batteryLevelReported = null, batteryLevelEstimated = null,
                vescOperatingMode = null, vescWarning = null, vescStopReason = null,
                pitch = null, balanceAngle = null, roll = null, footpad = null, pwm = null))
    }

    private fun configuredContext(context: Context, dark: Boolean, fontScale: Float? = null): Context {
        val configuration = Configuration(context.resources.configuration)
        fontScale?.let { configuration.fontScale = it }
        val nightMask = Configuration.UI_MODE_NIGHT_MASK
        configuration.uiMode = (configuration.uiMode and nightMask.inv()) or
            (if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO)
        return context.createConfigurationContext(configuration)
    }

    private fun mode(dark: Boolean) = if (dark) "dark" else "light"

    private fun descendants(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is android.view.ViewGroup) {
            for (index in 0 until view.childCount) yieldAll(descendants(view.getChildAt(index)))
        }
    }

    private fun device(id: String, name: String, serviceUuid: String): NearbyPev {
        val candidate = mobileDiscoveryCandidateFromAdvertisement(
            id,
            name,
            listOf(DiscoveryServiceUuid(UUID.fromString(serviceUuid).wireBytes())),
        )
        return NearbyPev(id, candidate.displayName, -54, candidate.isPickerCandidate, candidate, name)
    }
}

internal object NativeSurfaceCapture {
    private const val WIDTH_DP = 393
    private const val HEIGHT_DP = 852

    fun save(view: View, name: String, widthDp: Int = WIDTH_DP, heightDp: Int = HEIGHT_DP) {
        val density = view.resources.displayMetrics.density
        val width = (widthDp * density).toInt()
        val height = (heightDp * density).toInt()
        var settled = false
        repeat(4) {
            if (!settled) {
                view.measure(
                    View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
                )
                view.layout(0, 0, width, height)
                // TextView finishes scrolling at pre-draw; auto-size can request another layout.
                val cancelled = view.viewTreeObserver.dispatchOnPreDraw()
                settled = !cancelled && !view.isLayoutRequested
            }
        }
        check(settled) { "$name did not settle after four native layout/pre-draw traversals" }
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            canvas.translate(-view.scrollX.toFloat(), -view.scrollY.toFloat())
            view.draw(canvas)
            val background = bitmap.getPixel(0, 0)
            val visibleSamples = (0 until height step 8).sumOf { y ->
                (0 until width step 8).count { x -> bitmap.getPixel(x, y) != background }
            }
            check(visibleSamples > 32) { "$name rendered a blank surface on its first layout" }
            val output = File(System.getProperty("cutout.ui.artifacts") ?: "build/test-artifacts/ui")
            check(output.isDirectory || output.mkdirs()) { "Could not create UI artifact directory: $output" }
            File(output, "$name.layout.txt").writeText(layoutDescription(view))
            File(output, "$name.png").outputStream().use { stream ->
                check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, stream)) { "Could not encode $name.png" }
            }
        } finally {
            bitmap.recycle()
        }
    }

    private fun layoutDescription(view: View, depth: Int = 0): String = buildString {
        append("  ".repeat(depth))
        append("${view.javaClass.simpleName} tag=${view.tag} bounds=${view.left},${view.top},${view.right},${view.bottom}")
        append(" measured=${view.measuredWidth}x${view.measuredHeight} scroll=${view.scrollX},${view.scrollY} visibility=${view.visibility} alpha=${view.alpha}")
        if (view is android.widget.TextView) {
            append(" text=${view.text} size=${view.textSize} color=${view.currentTextColor} gravity=${view.gravity}")
            append(" paintWidth=${view.paint.measureText(view.text.toString())}")
            view.layout?.takeIf { it.lineCount > 0 }?.let {
                append(" line=${it.getLineLeft(0)},${it.getLineWidth(0)},${it.getLineRight(0)} layoutWidth=${it.width}")
            }
        }
        appendLine()
        if (view is android.view.ViewGroup) {
            for (index in 0 until view.childCount) append(layoutDescription(view.getChildAt(index), depth + 1))
        }
    }
}
