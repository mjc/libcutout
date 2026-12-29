package lol.cutout.ffitest

import android.app.Activity
import android.content.res.Configuration
import android.content.Intent
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.ScrollView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import lol.cutout.BlePresentation
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.MainActivity
import lol.cutout.RideDashboardView
import lol.cutout.RideMetricFormatting
import org.junit.Test
import java.util.Locale
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationState
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSummaryDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreTelemetryStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapLiveActivityStatisticsDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationDemandDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationRecoveryActionDto
import uniffi.cutout_mobile_ffi.MobileRideMapSnapshotLocationAcquisitionDto
import uniffi.cutout_mobile_ffi.MobileRideMapSpeedDto
import uniffi.cutout_mobile_ffi.MobileRideMapSpeedSourceDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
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
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences

/** Presentation-only state copies over the existing Rust replay; no wire claim is made. */
open class RideDashboardProjectionTest {
    @Test
    fun rustOperatingStateControlsEucStatusAndTelemetryViewsStayStable() = withActivity { activity ->
        val replay = productionReplayPresentation()
        val ui = CutoutUi(activity)
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)

        // The replay's retained speed is intentionally left unchanged as status states vary.
        val states = listOf(
            RideOperatingState.PARKED to "euc.status.parked",
            RideOperatingState.STANDING to "euc.status.standing",
            RideOperatingState.RIDING to "euc.status.riding",
            RideOperatingState.CHARGING to "euc.status.charging",
        )
        var originalSpeed: String? = null
        var speedView: TextView? = null
        var gaugeView: View? = null
        for ((state, labelKey) in states) {
            ride.render(replay.withTelemetry(operatingState = state))
            val currentSpeed = tagged<TextView>(ride, "ride.hero.speed")
            if (speedView == null) {
                speedView = currentSpeed
                gaugeView = tagged(ride, "ride.horizon.more_readings")
                originalSpeed = currentSpeed.text.toString()
            } else {
                check(currentSpeed === speedView) { "State-only Rust update replaced the speed view" }
                check(tagged<View>(ride, "ride.horizon.more_readings") === gaugeView) { "State-only update replaced headroom gauge" }
            }
            check(currentSpeed.text.toString() == originalSpeed) {
                "Synthetic operating state changed the replay speed value"
            }
            val expectedStatus = ui.label(labelKey)
            check(expectedStatus != activity.getString(lol.cutout.R.string.setting_unknown)) {
                "Missing Ride localization key $labelKey"
            }
            check(hasLocalizedText(ride, ui, activity, labelKey)) { "$state did not use localized $labelKey" }
        }
        check(ui.label("euc.status.standing") == "Stationary") {
            "Standing must use neutral stationary wording"
        }
        check(ui.label("euc.status.standing") != ui.label("euc.status.parked")) {
            "Standing must remain distinct from explicitly parked telemetry"
        }
        val speedUnit = activity.getString(lol.cutout.R.string.speed_unit)
        check(speedUnit == "mph") { "Ride speed unit no longer matches Swift RideUnits" }
        val replaySpeed = checkNotNull(replay.telemetry?.speed).value.value.toDouble()
        val expectedSpeed = String.format(Locale.getDefault(), "%.1f", replaySpeed * 0.0022369362920544)
        check(originalSpeed == expectedSpeed) { "Ride speed did not use Swift's millimeters-per-second to mph conversion" }
        check(children(ride).filterIsInstance<TextView>().any { it.text.toString().trim() == speedUnit }) {
            "The Ride hero did not render its localized speed unit"
        }
    }

    @Test
    fun identifiedEucRetainsInstrumentsWhileRustReadinessIsPendingWithoutRetainingReadings() = withActivity { activity ->
        val replay = productionReplayPresentation()
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        ride.render(replay)
        val speed = tagged<TextView>(ride, "ride.hero.speed")
        val gauge = tagged<View>(ride, "ride.horizon.more_readings")
        val verifiedSpeed = speed.text.toString()
        check(verifiedSpeed.isNotBlank() && verifiedSpeed != activity.getString(lol.cutout.R.string.unavailable))

        val pending = replay.copy(
            link = fixtureLink(checkNotNull(replay.session).copy(
                connection = checkNotNull(replay.session).connection.copy(
                    readiness = MobileConnectionReadinessDto.PENDING,
                ),
            )),
        )
        ride.render(pending)
        check(tagged<TextView>(ride, "ride.hero.speed") === speed) {
            "Pending Rust readiness replaced the identified EUC speed instrument"
        }
        check(tagged<View>(ride, "ride.horizon.more_readings") === gauge) {
            "Pending Rust readiness replaced the identified EUC headroom instrument"
        }
        check(speed.text.toString() == activity.getString(lol.cutout.R.string.unavailable)) {
            "Unverified readiness retained a previously verified speed reading"
        }
        check(speed.text.toString() != verifiedSpeed)

        ride.render(replay)
        check(tagged<TextView>(ride, "ride.hero.speed") === speed)
        check(speed.text.toString() == verifiedSpeed) {
            "Verified readiness did not restore the current Rust speed on the retained instrument"
        }
    }

    @Test
    fun vescLayoutUsesOnewheelRidgesOnlyForResolvedOnewheel() = withActivity { activity ->
        val replay = productionReplayPresentation().withVesc(
            footpad = MobileFootpadTelemetryDto(1u, MobileFootpadContactState.BOTH, null, null),
        )
        val session = checkNotNull(replay.session)
        val identity = checkNotNull(session.identity)
        for (fontScale in listOf(1f, 2f)) {
            val context = activity.createConfigurationContext(
                Configuration(activity.resources.configuration).apply { this.fontScale = fontScale },
            )
            val ride = RideDashboardView(context, {}, {})
            activity.setContentView(ride)
            ride.render(replay)
            val speed = tagged<TextView>(ride, "ride.hero.speed").text.toString()
            check(hasFootpadRidge(ride)) {
                "Validated Refloat lost its existing balance surface at font scale $fontScale"
            }
            for (kind in MobileVehicleKindDto.entries) {
                for (application in listOf(null, MobileVescApplicationDiscoveryDto.PENDING, MobileVescApplicationDiscoveryDto.ABSENT)) {
                    ride.render(replay.copy(link = fixtureLink(session.copy(identity = identity.copy(
                        vehicleKind = kind, vescApplication = application,
                    )))))
                    layout(ride, 1080, 1920)
                    check(hasFootpadRidge(ride) == (kind == MobileVehicleKindDto.ONEWHEEL)) {
                        "$kind/$application showed the wrong ridge surface at font scale $fontScale"
                    }
                    if (kind == MobileVehicleKindDto.ONEWHEEL || kind == MobileVehicleKindDto.ELECTRIC_UNICYCLE) {
                        check(tagged<View>(ride, "euc.ride.headroom").visibility == View.VISIBLE) {
                            "$kind/$application did not use the resolved Rust Balance headroom layout"
                        }
                    } else {
                        check(children(ride).none { it.tag == "euc.ride.headroom" }) {
                            "$kind/$application exposed headroom outside the resolved Balance layout"
                        }
                    }
                    check(tagged<TextView>(ride, "ride.hero.speed").text.toString() == speed) {
                        "Changing the resolved Balance layout discarded reported speed"
                    }
                }
            }
            ride.render(replay)
            check(hasFootpadRidge(ride)) {
                "A later validated Refloat projection did not restore its balance surface"
            }
        }
    }

    @Test
    fun vescPresentationUsesRustModeWarningsStopsAndFootpadEnums() = withActivity { activity ->
        val replay = productionReplayPresentation()
        val ui = CutoutUi(activity)
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)

        val darkride = replay.withVesc(
            operatingState = RideOperatingState.UNKNOWN,
            mode = MobileVescRideOperatingModeDto.DARKRIDE,
            warning = MobileVescRideWarningDto.NONE,
            stopReason = MobileVescRideStopReasonDto.NONE,
        )
        ride.render(darkride)
        check(hasLocalizedText(ride, ui, activity, "vesc.mode.darkride"))

        val bothFootpads = darkride.withVesc(
            warning = MobileVescRideWarningDto.LOW_VOLTAGE,
            footpad = MobileFootpadTelemetryDto(1u, MobileFootpadContactState.BOTH, null, null),
        )
        ride.render(bothFootpads)
        check(hasLocalizedText(ride, ui, activity, "vesc.warning.low_voltage"))
        check(tagged<View>(ride, "ride.horizon.backdrop").contentDescription.toString().contains(localized(ui, activity, "footpad.contact.both")))

        val neitherFootpad = bothFootpads.withVesc(
            warning = MobileVescRideWarningDto.NONE,
            stopReason = MobileVescRideStopReasonDto.PITCH,
            footpad = MobileFootpadTelemetryDto(0u, MobileFootpadContactState.NONE, null, null),
        )
        ride.render(neitherFootpad)
        check(hasLocalizedText(ride, ui, activity, "vesc.stop.pitch"))
        check(tagged<View>(ride, "ride.horizon.backdrop").contentDescription.toString().contains(localized(ui, activity, "footpad.contact.none")))

        // A decoded warning wins over a simultaneous stop reason, as on SwiftUI.
        val warningWins = neitherFootpad.withVesc(warning = MobileVescRideWarningDto.CURRENT)
        ride.render(warningWins)
        check(hasLocalizedText(ride, ui, activity, "vesc.warning.current"))
        check(!hasText(ride, localized(ui, activity, "vesc.stop.pitch")))
    }

    @Test
    fun verifiedStandardVescWithAbsentApplicationShowsConfirmedFaultWarning() = withActivity { activity ->
        val replay = productionReplayPresentation().withStandardVesc()
        val session = checkNotNull(replay.session)
        check(session.connection.readiness == MobileConnectionReadinessDto.VERIFIED)
        check(session.identity?.vescApplication == MobileVescApplicationDiscoveryDto.ABSENT)

        val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong())
        val telemetry = checkNotNull(replay.telemetry).copy(
            atMs = now,
            operatingState = RideOperatingState.RIDING,
            vescWarning = MobileVescRideWarningDto.LOW_VOLTAGE,
            vescStopReason = MobileVescRideStopReasonDto.NONE,
        )
        val ride = RideDashboardView(activity, {}, {})
        val ui = CutoutUi(activity)
        activity.setContentView(ride)
        ride.render(replay.copy(telemetry = telemetry))

        check(hasLocalizedText(ride, ui, activity, "vesc.warning.low_voltage")) {
            "Verified standard VESC with absent application discovery suppressed its confirmed low-voltage warning"
        }
    }

    @Test
    fun resizeRebuildsGeometryAndImmediatelyReappliesLatestRustValues() = withActivity { activity ->
        val presentation = productionReplayPresentation().withFreshTelemetry()
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        ride.render(presentation)
        val width = (360 * activity.resources.displayMetrics.density).toInt()
        val height = (800 * activity.resources.displayMetrics.density).toInt()
        layout(ride, width, height)
        val expected = tagged<TextView>(ride, "ride.hero.speed").text.toString()
        check(expected.isNotBlank() && expected != activity.getString(lol.cutout.R.string.unavailable))
        checkLaidOutInstrumentBounds(ride)

        // Force a landscape/size-class transition without waiting for another telemetry event.
        layout(ride, height, width)
        val afterResize = tagged<TextView>(ride, "ride.hero.speed").text.toString()
        check(afterResize == expected) { "Geometry rebuild discarded the most recent Rust speed" }
        checkLaidOutInstrumentBounds(ride)
        check(ride.currentDetailsSnapshot().any { it.label == activity.getString(lol.cutout.R.string.pwm_headroom) }) {
            "Geometry rebuild did not restore the current Rust headroom value"
        }
    }

    @Test
    fun speedAutoSizeFitsTextWithinConstrainedRideWidth() = withActivity { activity ->
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        ride.render(productionReplayPresentation())
        val width = (320 * activity.resources.displayMetrics.density).toInt()
        val height = (760 * activity.resources.displayMetrics.density).toInt()
        layout(ride, width, height)
        ride.viewTreeObserver.dispatchOnPreDraw()

        val speed = tagged<TextView>(ride, "ride.hero.speed")
        val line = checkNotNull(speed.layout) { "Speed has no measured text layout after pre-draw" }
        val availableWidth = speed.width - speed.compoundPaddingLeft - speed.compoundPaddingRight
        check(line.lineCount == 1) { "Speed should stay on a single line at constrained phone width" }
        check(line.getLineWidth(0) <= availableWidth + 1f) {
            "Autosized speed text width ${line.getLineWidth(0)} exceeds its available width $availableWidth"
        }
    }

    @Test
    fun phoneGpsSpeedUsesRustReadbackWithoutReplacingWheelSpeed() = withActivity { activity ->
        val replay = productionReplayPresentation()
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        ride.render(replay)
        ride.applyDisplayPreferences(mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
            tiles = listOf(MobileRideTelemetryTileKindDto.GPS_SPEED),
        ))
        val wheelSpeed = tagged<TextView>(ride, "ride.hero.speed")
        val originalWheelSpeed = wheelSpeed.text.toString()
        val gauge = tagged<View>(ride, "ride.horizon.more_readings")
        val gpsSpeed = tagged<TextView>(ride, "ride.metric.tile.gps_speed")

        val state = MobilePhoneLocationState()
        val sample = MobilePhoneLocationSampleDto(
            wallClockUnixMs = 1_700_000_000_000UL,
            sourceTimestampUnixSeconds = null,
            latitudeDegrees = 39.7392358,
            longitudeDegrees = -104.990251,
            altitudeMeters = 1_609.344,
            horizontalAccuracyMeters = 1.0,
            verticalAccuracyMeters = 1.0,
            speedMetersPerSecond = 4.47040025,
            speedAccuracyMetersPerSecond = 0.2,
            courseDegrees = 271.5,
            courseAccuracyDegrees = 3.0,
        )
        state.ingestAt(sample, 1_000UL)
        val fresh = state.currentReadbackAt(2_000UL)
        ride.renderPhoneSpeed(fresh)
        val normalizedGpsMph = checkNotNull(fresh.snapshot.gpsSpeed).value.value.toDouble() * 0.0022369362920544
        val expectedGps = String.format(Locale.getDefault(), "%.1f %s", normalizedGpsMph, RideMetricFormatting.speedUnit(activity))
        check(gpsSpeed.text.toString() == expectedGps) {
            "GPS speed did not use Rust's normalized phone speed"
        }
        check(tagged<TextView>(ride, "ride.hero.speed") === wheelSpeed)
        check(wheelSpeed.text.toString() == originalWheelSpeed) { "Phone speed replaced Rust-selected wheel speed" }
        check(tagged<View>(ride, "ride.horizon.more_readings") === gauge)

        val stale = state.currentReadbackAt(3_001UL)
        ride.renderPhoneSpeed(stale)
        check(gpsSpeed.text.toString() == activity.getString(lol.cutout.R.string.unavailable)) {
            "Stale GPS value must not be shown as current"
        }

        state.clear()
        ride.renderPhoneSpeed(state.currentReadbackAt(4_000UL))
        check(gpsSpeed.text.toString() == activity.getString(lol.cutout.R.string.unavailable))
    }

    @Test
    fun largeTextUsesScrollableSingleColumnReadingsAndKeepsRustValuesAfterResize() = withActivity { activity ->
        val configuration = Configuration(activity.resources.configuration).apply { fontScale = 2f }
        val accessibleContext = activity.createConfigurationContext(configuration)
        val ride = RideDashboardView(accessibleContext, {}, {})
        activity.setContentView(ride)
        ride.render(productionReplayPresentation())
        ride.applyDisplayPreferences(mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE).copy(
            tiles = listOf(MobileRideTelemetryTileKindDto.GPS_SPEED),
        ))
        val width = (360 * activity.resources.displayMetrics.density).toInt()
        val height = (640 * activity.resources.displayMetrics.density).toInt()
        layout(ride, width, height)

        val disclosure = tagged<View>(ride, "ride.horizon.more_readings")
        check(disclosure.isClickable && disclosure.isFocusable)
        check(disclosure.minimumHeight >= (44 * activity.resources.displayMetrics.density).toInt())
        val values = ride.currentDetailsSnapshot().associate { it.label to it.value }
        check(values.isNotEmpty() && values.values.all(String::isNotBlank)) {
            "Horizon details omitted the Rust-projected readings at large text"
        }
        val gpsState = MobilePhoneLocationState()
        gpsState.ingestAt(
            MobilePhoneLocationSampleDto(
                wallClockUnixMs = 1_700_000_000_000UL,
                sourceTimestampUnixSeconds = null,
                latitudeDegrees = 39.7392358,
                longitudeDegrees = -104.990251,
                altitudeMeters = 1_609.344,
                horizontalAccuracyMeters = 1.0,
                verticalAccuracyMeters = 1.0,
                speedMetersPerSecond = 4.47040025,
                speedAccuracyMetersPerSecond = 0.2,
                courseDegrees = 271.5,
                courseAccuracyDegrees = 3.0,
            ),
            1_000UL,
        )
        ride.renderPhoneSpeed(gpsState.currentReadbackAt(1_000UL))
        check(tagged<TextView>(ride, "ride.metric.tile.gps_speed").text.toString() != activity.getString(lol.cutout.R.string.unavailable)) {
            "Large-text EUC hero omitted the independent phone speed readback"
        }
        layout(ride, height, width)
        check(values == ride.currentDetailsSnapshot().associate { it.label to it.value }) {
            "Resize discarded the latest Rust readings"
        }
    }

    @Test
    fun backfireRideShowsBoardTripAndOdometerWhenARouteIsRecording() = withActivity { activity ->
        val replay = productionReplayPresentation()
        val session = checkNotNull(replay.session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.BACKFIRE,
            vehicleKind = MobileVehicleKindDto.ESKATE,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = null,
            vescApplicationQuery = null,
            model = null,
        )
        fun distance(millimetres: ULong) = DistanceReading(
            Distance(millimetres), MobileValueSourceDto.REPORTED,
            MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED,
        )
        val ride = RideDashboardView(activity, {}, {})
        val ui = CutoutUi(activity)
        activity.setContentView(ride)
        ride.render(replay.copy(
            link = fixtureLink(session.copy(identity = identity)),
            telemetry = checkNotNull(replay.telemetry).copy(
                distance = distance(87_800_000UL),
                tripDistance = distance(100_000UL),
            ),
        ))
        val token = session.connection.token?.platformIdentifier
        ride.renderRecording(recordingProjection(token))

        val trip = RideMetricFormatting.distance(activity, 100.0)
        val odometer = RideMetricFormatting.distance(activity, 87_800.0)
        val route = RideMetricFormatting.distance(activity, 1_609.344)
        check(tagged<TextView>(ride, "ride.metric.board_trip").text.toString() == trip) {
            "Backfire trip should show the board trip"
        }
        check(tagged<TextView>(ride, "ride.metric.odometer").text.toString() == odometer) {
            "Backfire odometer should show the board lifetime distance"
        }
        check(trip != route && odometer != route) { "Board distances collided with the recorded route" }
        check(hasLocalizedText(ride, ui, activity, "vesc.metric.trip"))
        check(hasLocalizedText(ride, ui, activity, "ride.metric.odometer"))
    }

    @Test
    fun standardVescUsesEnergyAndRecordingInstrumentsWithoutBalanceBoardReadings() = withActivity { activity ->
        val replay = productionReplayPresentation().withStandardVesc()
        val ride = RideDashboardView(activity, {}, {})
        val ui = CutoutUi(activity)
        activity.setContentView(ride)
        ride.render(replay)
        check(tagged<TextView>(ride, "ride.hero.speed").text.toString() == activity.getString(lol.cutout.R.string.unavailable)) {
            "Standard VESC without Rust drivetrain speed must remain unavailable"
        }
        val voltage = checkNotNull(replay.telemetry?.voltage).value.value
        val expectedVoltage = String.format(Locale.getDefault(), "%.1f V", voltage.toDouble() / 1000)
        check(detailValue(ride, ui.label("vesc.metric.pack_voltage")) == expectedVoltage)
        listOf("vesc.metric.trip", "vesc.metric.ride_time", "vesc.metric.battery_current",
            "vesc.metric.controller_temperature", "vesc.metric.motor_temperature").forEach { key ->
            check(detailValue(ride, ui.label(key)) != null) { "Standard Ride omitted $key" }
        }
        assertNoBalanceInstruments(ride, ui)
        check(children(ride).filterIsInstance<ScrollView>().all { it.isShown })

        // A retained estimated SOC is presented as an estimate; voltage is the fallback.
        val replayTelemetry = checkNotNull(productionReplayPresentation().telemetry)
        val battery = checkNotNull(replayTelemetry.batteryLevelReported ?: replayTelemetry.batteryLevelEstimated)
        ride.render(replay.copy(telemetry = checkNotNull(replay.telemetry).copy(
            batteryLevelReported = null,
            batteryLevelReportedObservedAtMs = null,
            batteryLevelEstimated = battery.copy(source = MobileValueSourceDto.ESTIMATED),
            batteryLevelEstimatedObservedAtMs = replay.telemetry?.atMs,
        )))
        check(detailValue(ride, activity.getString(lol.cutout.R.string.battery)) == "≈${battery.value.value}%")
        ride.render(replay)
        check(detailValue(ride, ui.label("vesc.metric.pack_voltage")) == expectedVoltage)
    }

    @Test
    fun userClassifiedStandardVescUsesRustBalanceLayoutAndFreshPwmHeadroom() = withActivity { activity ->
        val replay = productionReplayPresentation().withStandardVesc()
        val session = checkNotNull(replay.session)
        val identity = checkNotNull(session.identity)
        val telemetry = checkNotNull(replay.telemetry)
        checkNotNull(telemetry.pwm) { "Production replay needs a PWM sample for the headroom regression" }
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val freshTelemetry = telemetry.copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            pwmObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)

        for (kind in listOf(MobileVehicleKindDto.ONEWHEEL, MobileVehicleKindDto.ELECTRIC_UNICYCLE)) {
            ride.render(replay.copy(
                link = fixtureLink(session.copy(identity = identity.copy(
                    vehicleKind = kind,
                    classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
                    classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                ))),
                telemetry = freshTelemetry,
            ))
            layout(ride, 1080, 2200)

            val gauge = tagged<View>(ride, "euc.ride.headroom")
            check(gauge.visibility == View.VISIBLE) {
                "User-classified standard VESC $kind did not follow the Rust Balance layout"
            }
            check(gauge.contentDescription?.toString()?.contains("%") == true) {
                "User-classified standard VESC $kind did not show its fresh PWM headroom"
            }
            val headroom = detailValue(ride, activity.getString(lol.cutout.R.string.pwm_headroom))
            check(headroom != null && headroom != activity.getString(lol.cutout.R.string.unavailable) && headroom != "--") {
                "User-classified standard VESC $kind did not expose the current PWM metric"
            }
        }
    }

    @Test
    fun horizonBackdropAccessibilityReportsContactAndQualifiedAdcChannels() = withActivity { activity ->
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val footpad = MobileFootpadTelemetryDto(
            state = 3u,
            contactState = MobileFootpadContactState.BOTH,
            adc1Milliunits = 0,
            adc2Milliunits = 2_000,
            adc1ScaleMaxMilliunits = 3_000u.toUShort(),
            adc2ScaleMaxMilliunits = 8_000u.toUShort(),
        )
        val replay = productionReplayPresentation().withVesc(footpad = footpad)
        val session = checkNotNull(replay.session)
        val telemetry = checkNotNull(replay.telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            footpad = footpad,
            footpadContactObservedAtMs = null,
            footpadAdc1ObservedAtMs = MobileMonotonicMillisDto(nowMs),
            footpadAdc2ObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        ride.render(replay.copy(link = fixtureLink(session), telemetry = telemetry))
        layout(ride, 1080, 2200)

        val backdrop = tagged<View>(ride, "ride.horizon.backdrop")
        val semantics = checkNotNull(backdrop.contentDescription).toString()
        check(semantics.contains(activity.getString(lol.cutout.R.string.ride_footpad_contact_unavailable))) {
            "Unknown aggregate contact was not exposed as unavailable: $semantics"
        }
        check(semantics.contains(activity.getString(lol.cutout.R.string.ride_footpad_channel_zero))) {
            "A valid zero left ADC signal was not distinguished from unavailable: $semantics"
        }
        check(semantics.contains(activity.getString(lol.cutout.R.string.ride_footpad_channel_percent, 25, 0))) {
            "The right ADC signal did not use its trusted scale in the accessible summary: $semantics"
        }
        check(!semantics.contains("volt", ignoreCase = true) && !semantics.contains("force", ignoreCase = true)) {
            "Raw ADC signal must not be described as calibrated force or voltage: $semantics"
        }

        val rightUnavailable = telemetry.copy(
            footpad = footpad.copy(adc2Milliunits = null, adc2ScaleMaxMilliunits = null),
            footpadAdc2ObservedAtMs = null,
        )
        ride.render(replay.copy(link = fixtureLink(session), telemetry = rightUnavailable))
        layout(ride, 1080, 2200)
        val unavailableSemantics = checkNotNull(backdrop.contentDescription).toString()
        check(unavailableSemantics.contains(activity.getString(lol.cutout.R.string.ride_footpad_channel_unavailable))) {
            "A missing right ADC sample was not reported as unavailable: $unavailableSemantics"
        }
    }

    @Test
    fun standardVescFollowsResolvedBalanceLayoutWithoutInferringRefloatApplication() = withActivity { activity ->
        val ride = RideDashboardView(activity, {}, {})
        activity.setContentView(ride)
        val replay = productionReplayPresentation().withStandardVesc()
        val session = checkNotNull(replay.session)
        val identity = checkNotNull(session.identity)
        for (kind in listOf(MobileVehicleKindDto.UNKNOWN, MobileVehicleKindDto.ESKATE)) {
            for (application in listOf(null, MobileVescApplicationDiscoveryDto.PENDING, MobileVescApplicationDiscoveryDto.ABSENT)) {
                ride.render(replay.copy(link = fixtureLink(session.copy(identity = identity.copy(
                    vehicleKind = kind, vescApplication = application)))))
                assertNoBalanceInstruments(ride, CutoutUi(activity))
            }
        }

        for (kind in listOf(MobileVehicleKindDto.ONEWHEEL, MobileVehicleKindDto.ELECTRIC_UNICYCLE)) {
            for (application in listOf(null, MobileVescApplicationDiscoveryDto.PENDING, MobileVescApplicationDiscoveryDto.ABSENT)) {
                ride.render(replay.copy(link = fixtureLink(session.copy(identity = identity.copy(
                    vehicleKind = kind,
                    classificationProvenance = MobileVehicleClassificationProvenanceDto.USER_PROVIDED,
                    classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
                    vescApplication = application,
                )))))
                check(tagged<View>(ride, "euc.ride.headroom").visibility == View.VISIBLE) {
                    "$kind should keep the Balance headroom selected by Rust for a standard VESC"
                }
                val expected = if (kind == MobileVehicleKindDto.ONEWHEEL) {
                    MobileHorizonFootpadRidgeModeDto.UNAVAILABLE
                } else {
                    MobileHorizonFootpadRidgeModeDto.HIDDEN
                }
                check(footpadRidgeMode(ride) == expected) {
                    "$kind/$application must not invent pressure when there are no samples"
                }
            }
        }

        ride.render(replay.withVesc())
        check(hasFootpadRidge(ride))
    }

    @Test
    fun standardVescClearsUnverifiedReadingsAndPreservesGeometryAcrossTextSizes() = withActivity { activity ->
        val replay = productionReplayPresentation().withStandardVesc()
        for (fontScale in listOf(1f, 2f)) {
            val context = activity.createConfigurationContext(Configuration(activity.resources.configuration).apply {
                this.fontScale = fontScale
            })
            val ride = RideDashboardView(context, {}, {})
            activity.setContentView(ride)
            ride.render(replay)
            val width = (360 * context.resources.displayMetrics.density).toInt()
            val height = (760 * context.resources.displayMetrics.density).toInt()
            layout(ride, width, height)
            val energyLabel = CutoutUi(context).label("vesc.metric.pack_voltage")
            val before = checkNotNull(detailValue(ride, energyLabel))
            check(before != context.getString(lol.cutout.R.string.unavailable))
            layout(ride, height, width)
            check(detailValue(ride, energyLabel) == before)
            assertNoBalanceInstruments(ride, CutoutUi(context))
            val session = checkNotNull(replay.session)
            ride.render(replay.copy(link = fixtureLink(session.copy(connection = session.connection.copy(
                readiness = MobileConnectionReadinessDto.PENDING)))))
            check(detailValue(ride, energyLabel) == context.getString(lol.cutout.R.string.unavailable))
            ride.render(replay)
            check(detailValue(ride, energyLabel) == before)
        }
    }

    @Test
    fun standardVescRecordingSummaryUsesRustStatisticsAndClearsTerminalValues() = withActivity { activity ->
        val ride = RideDashboardView(activity, {}, {})
        val ui = CutoutUi(activity)
        activity.setContentView(ride)
        val replay = productionReplayPresentation().withStandardVesc()
        val connected = checkNotNull(replay.session?.connection?.token?.platformIdentifier)
        ride.render(replay)
        val recording = recordingProjection(connected)
        ride.renderRecording(recording)
        val unavailable = activity.getString(lol.cutout.R.string.unavailable)
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == "1:05")
        val trip = detailValue(ride, ui.label("vesc.metric.trip"))
        check(trip != unavailable)
        val width = (360 * activity.resources.displayMetrics.density).toInt()
        val height = (760 * activity.resources.displayMetrics.density).toInt()
        layout(ride, height, width)
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == "1:05")
        check(detailValue(ride, ui.label("vesc.metric.trip")) == trip)
        ride.renderRecording(recording.copy(associatedVehicle = "other-board"))
        check(detailValue(ride, ui.label("vesc.metric.trip")) == unavailable)
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == unavailable)
        val session = checkNotNull(replay.session)
        val token = checkNotNull(session.connection.token)
        ride.render(replay.copy(link = fixtureLink(session.copy(connection = session.connection.copy(
            token = token.copy(platformIdentifier = "other-board"))))))
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == "1:05")
        check(detailValue(ride, ui.label("vesc.metric.trip")) == trip)
        ride.render(replay)
        check(detailValue(ride, ui.label("vesc.metric.trip")) == unavailable)
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == unavailable)
        ride.renderRecording(recording.copy(associatedVehicle = null))
        check(detailValue(ride, ui.label("vesc.metric.trip")) == unavailable)
        ride.renderRecording(recording)
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == "1:05")
        check(detailValue(ride, ui.label("vesc.metric.trip")) == trip)
        ride.renderRecording(recording.copy(summary = recording.summary.copy(pointCount = 0UL)))
        check(detailValue(ride, ui.label("vesc.metric.trip")) == unavailable)
        ride.renderRecording(recording.copy(state = MobileRideLifecycleStateDto.STOPPED, liveActivityStatistics = null))
        check(detailValue(ride, ui.label("vesc.metric.ride_time")) == unavailable)
        ride.renderRecording(null)
        check(detailValue(ride, ui.label("vesc.metric.trip")) == unavailable)
    }

    @Test
    fun standardRideActionsUseTheExistingTuneAndVehicleChoiceRoutes() = withActivity { activity ->
        var openedTune = 0
        var choseKind = 0
        val ride = RideDashboardView(activity, {}, {}, onOpenDisplaySettings = { openedTune++ },
            onChooseVehicleKind = { choseKind++ })
        activity.setContentView(ride)
        val replay = productionReplayPresentation().withStandardVesc()
        ride.render(replay)
        tagged<View>(ride, "ride.customize-display").performClick()
        check(openedTune == 1)
        val session = checkNotNull(replay.session)
        ride.render(replay.copy(link = fixtureLink(session.copy(identity = checkNotNull(session.identity).copy(
            vehicleKind = MobileVehicleKindDto.UNKNOWN,
            classificationRequirement = MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED)))))
        tagged<View>(ride, "ride.choose-vehicle-kind").performClick()
        check(choseKind == 1)
        assertNoBalanceInstruments(ride, CutoutUi(activity))
    }

    @Test
    fun unresolvedVescClassificationShowsSetupUntilRustResolvesTheVehicle() = withActivity { activity ->
        val replay = productionReplayPresentation().withStandardVesc()
        val session = checkNotNull(replay.session)
        val identity = checkNotNull(session.identity)
        val ui = CutoutUi(activity)
        for (fontScale in listOf(1f, 2f)) {
            var choices = 0
            var tuneOpens = 0
            val context = activity.createConfigurationContext(Configuration(activity.resources.configuration).apply {
                this.fontScale = fontScale
            })
            val ride = RideDashboardView(context, {}, {}, onOpenTune = { tuneOpens++ },
                onOpenDisplaySettings = { tuneOpens++ },
                onChooseVehicleKind = { choices++ })
            activity.setContentView(ride)
            ride.render(replay)
            check(children(ride).any { it.tag == "ride.hero.speed" })
            val energyLabel = ui.label("vesc.metric.pack_voltage")
            val verifiedEnergy = checkNotNull(detailValue(ride, energyLabel))

            for (requirement in listOf(MobileVehicleClassificationRequirementDto.PENDING,
                MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED)) {
                ride.render(replay.copy(link = fixtureLink(session.copy(identity = identity.copy(
                    vehicleKind = MobileVehicleKindDto.UNKNOWN,
                    classificationRequirement = requirement,
                    vescApplication = if (requirement == MobileVehicleClassificationRequirementDto.PENDING)
                        MobileVescApplicationDiscoveryDto.PENDING else MobileVescApplicationDiscoveryDto.ABSENT)))))
                val width = (360 * context.resources.displayMetrics.density).toInt()
                val height = (760 * context.resources.displayMetrics.density).toInt()
                for ((w, h) in listOf(width to height, height to width)) {
                    layout(ride, w, h)
                    check(children(ride).any { it.tag == "ride.hero.speed" }) {
                        "$requirement hid common Ride speed surface during verified pending classification"
                    }
                    check(children(ride).none { it.tag == "ride.horizon.more_readings" ||
                        it.tag == "ride.customize-display" }) {
                        "$requirement exposed vehicle-specific Ride controls before Rust resolved vehicle classification"
                    }
                }
                if (requirement == MobileVehicleClassificationRequirementDto.PENDING) {
                    check(hasText(ride, localized(ui, activity, "device.type.discovery_pending")))
                    check(children(ride).none { it.tag == "ride.choose-vehicle-kind" }) {
                        "Pending discovery offered physical classification before Rust requested it"
                    }
                } else {
                    check(hasText(ride, localized(ui, activity, "device.type.choose.explanation")))
                    val choiceButton = tagged<TextView>(ride, "ride.choose-vehicle-kind")
                    val choiceLabel = localized(ui, activity, "device.type.choose")
                    check(choiceButton.text.isNotBlank() && choiceButton.text.toString() != "device.type.choose" &&
                        choiceButton.text.toString() == choiceLabel) {
                        "Vehicle choice displayed an incorrect localization"
                    }
                    choiceButton.performClick()
                    check(choices == 1)
                    check(tuneOpens == 0) { "Classification choice opened Tune before vehicle resolution" }
                }
            }

            // A saved/restored classification is already resolved in Rust; no fresh native choice.
            ride.render(replay)
            check(detailValue(ride, energyLabel) == verifiedEnergy)
            tagged<View>(ride, "ride.customize-display").performClick()
            check(tuneOpens == 1 && choices == 1)
            check(children(ride).none { it.tag == "ride.choose-vehicle-kind" })
        }
    }

    private fun BlePresentation.withStandardVesc(): BlePresentation {
        val session = checkNotNull(session)
        return copy(link = fixtureLink(session.copy(identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC, vehicleKind = MobileVehicleKindDto.ESKATE,
            vescApplication = MobileVescApplicationDiscoveryDto.ABSENT,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED))),
            telemetry = checkNotNull(telemetry).copy(speed = null, batteryLevelReported = null,
                batteryLevelEstimated = null, vescOperatingMode = null, vescWarning = null,
                vescStopReason = null, pitch = null, footpad = null))
    }

    private fun assertNoBalanceInstruments(ride: RideDashboardView, ui: CutoutUi) {
        check(!hasFootpadRidge(ride) && children(ride).none { it.tag == "euc.ride.headroom" ||
            it.tag == "ride.accessible.metric.headroom" }) { "Standard VESC acquired balance-board instruments" }
        listOf("vesc.metric.board_angle", "vesc.duty_headroom.label", "footpad.title", "ride.safety.pwm_headroom").forEach {
            check(!hasText(ride, ui.label(it))) { "Generic/standard VESC displayed balance-specific $it" }
        }
    }

    /** Native presentation fixture over exported Rust projection fields; not wire/clock validation. */
    private fun recordingProjection(associatedVehicle: String?) = MobileRideMapCoreSnapshotDto(
        rideId = "ride-projection", revision = 1UL, recordingToken = null, commandToken = null,
        locationAcquisition = MobileRideMapSnapshotLocationAcquisitionDto(MobileRideMapAvailabilityDto.READY,
            MobileRideMapLocationDemandDto.RECORD, MobileRideMapLocationRecoveryActionDto.NONE),
        state = MobileRideLifecycleStateDto.ACTIVE, allowedActions = emptyList(),
        telemetryState = MobileRideMapCoreTelemetryStateDto.GPS_ONLY,
        summary = MobileRideMapCoreSummaryDto(2UL, 1609.344, 65_000UL,
            MobileRideMovingTimeDto.Unavailable, MobileRideElapsedTimeDto.Unavailable),
        liveActivityStatistics = MobileRideMapLiveActivityStatisticsDto(65_000UL, 1_609_344UL),
        liveSpeed = MobileRideMapSpeedDto(0, MobileRideMapSpeedSourceDto.UNAVAILABLE),
        segmentCount = 1UL, associatedVehicle = associatedVehicle, recordedBoundsAvailable = true,
    )

    private fun BlePresentation.withFreshTelemetry(): BlePresentation = copy(
        telemetry = checkNotNull(telemetry).copy(
            atMs = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().toULong()),
        ),
    )

    private fun BlePresentation.withTelemetry(operatingState: RideOperatingState): BlePresentation = copy(
        telemetry = checkNotNull(telemetry).copy(operatingState = operatingState),
    )

    private fun BlePresentation.withVesc(
        operatingState: RideOperatingState = RideOperatingState.RIDING,
        mode: MobileVescRideOperatingModeDto = MobileVescRideOperatingModeDto.NORMAL,
        warning: MobileVescRideWarningDto = MobileVescRideWarningDto.NONE,
        stopReason: MobileVescRideStopReasonDto = MobileVescRideStopReasonDto.NONE,
        footpad: MobileFootpadTelemetryDto? = null,
    ): BlePresentation {
        val session = checkNotNull(session)
        val identity = checkNotNull(session.identity).copy(
            protocol = MobileProtocolFamilyDto.VESC,
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
            classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
            vescApplication = MobileVescApplicationDiscoveryDto.REFLOAT,
            vescApplicationQuery = null,
            model = null,
        )
        val now = MobileMonotonicMillisDto(SystemClock.elapsedRealtime().coerceAtLeast(1L).toULong())
        return copy(
            link = fixtureLink(session.copy(identity = identity)),
            telemetry = checkNotNull(telemetry).copy(
                atMs = now,
                operatingState = operatingState,
                vescOperatingMode = mode,
                vescWarning = warning,
                vescStopReason = stopReason,
                footpad = footpad,
                footpadContactObservedAtMs = footpad?.contactState?.let { now },
                footpadAdc1ObservedAtMs = footpad?.adc1Milliunits?.let { now },
                footpadAdc2ObservedAtMs = footpad?.adc2Milliunits?.let { now },
            ),
        )
    }

    private fun layout(view: View, width: Int, height: Int) {
        view.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, width, height)
    }

    private fun checkLaidOutInstrumentBounds(ride: RideDashboardView) {
        val speed = tagged<TextView>(ride, "ride.hero.speed")
        val gauge = tagged<View>(ride, "ride.horizon.more_readings")
        check(speed.width > 0 && speed.height > 0) {
            "Speed view had empty bounds on the first measured frame or after resize"
        }
        check(gauge.width > 0 && gauge.height > 0) {
            "Headroom gauge had empty bounds on the first measured frame or after resize"
        }
    }

    private fun withActivity(block: (MainActivity) -> Unit) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(
            Intent(instrumentation.targetContext, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        ) as MainActivity
        try {
            (activity.application as CutoutApplication).bluetooth.observe(null)
            (activity.application as CutoutApplication).bluetooth.stopScan()
            instrumentation.runOnMainSync { block(activity) }
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }
    }

    private fun hasText(root: View, expected: String): Boolean =
        children(root).filterIsInstance<TextView>().any { it.text.toString() == expected }

    private fun hasLocalizedText(root: View, ui: CutoutUi, activity: Activity, key: String): Boolean {
        val expected = localized(ui, activity, key)
        return hasText(root, expected) || children(root).any { it.contentDescription?.toString()?.contains(expected) == true }
    }

    private fun detailValue(ride: RideDashboardView, label: String): String? =
        ride.currentDetailsSnapshot().firstOrNull { it.label == label }?.value

    private fun localized(ui: CutoutUi, activity: Activity, key: String): String = ui.label(key).also {
        check(it != activity.getString(lol.cutout.R.string.setting_unknown)) { "Missing Ride localization key $key" }
    }

    private fun children(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(children(view.getChildAt(index)))
    }

    private inline fun <reified T : View> tagged(root: View, tag: String): T =
        children(root).firstOrNull { it.tag == tag } as? T ?: error("Missing ${T::class.java.simpleName} tagged $tag")

}

internal fun hasFootpadRidge(ride: RideDashboardView): Boolean =
    footpadRidgeMode(ride) != MobileHorizonFootpadRidgeModeDto.HIDDEN

private fun footpadRidgeMode(ride: RideDashboardView): MobileHorizonFootpadRidgeModeDto {
    val host = checkNotNull(ride.findViewWithTag<View>("ride.horizon.backdrop"))
    val backdrop = host.background as lol.cutout.HorizonBackdropDrawable
    val ridge = checkNotNull(backdrop.footpadRidge)
    val visible = ridge.mode != MobileHorizonFootpadRidgeModeDto.HIDDEN
    check(host.visibility == View.VISIBLE)
    check(host.importantForAccessibility == View.IMPORTANT_FOR_ACCESSIBILITY_YES)
    check(if (visible) !host.contentDescription.isNullOrBlank() else host.contentDescription == null)
    return ridge.mode
}
