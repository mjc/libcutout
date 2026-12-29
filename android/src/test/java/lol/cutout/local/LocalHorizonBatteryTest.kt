package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import java.time.Duration
import lol.cutout.BlePresentation
import lol.cutout.GarminConnectIqBridge
import lol.cutout.R
import lol.cutout.RideDashboardView
import lol.cutout.WearablePhoneBridge
import lol.cutout.wristFrame
import lol.cutout.ffitest.productionReplayPresentation
import lol.cutout.displayText
import lol.cutout.horizonBattery
import lol.cutout.horizonBatteryEstimatedInput
import lol.cutout.horizonBatteryReportedInput
import lol.cutout.resolvePackBattery
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
import uniffi.cutout_mobile_ffi.MobileChargeModeDto
import uniffi.cutout_mobile_ffi.MobileChargeModeReadingDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.RideOperatingState

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalHorizonBatteryTest {
    @Test
    fun commonAdapterUsesRustSelectionWithoutClampingOrAggregateClockFallback() {
        val nowMs = 10_000uL
        val reportedAt = 9_500uL
        val estimatedAt = 9_900uL
        val staleAt = nowMs - 2_001uL

        val base = checkNotNull(productionReplayPresentation().telemetry).copy(
            atMs = MobileMonotonicMillisDto(nowMs),
            speed = null,
            speedObservedAtMs = null,
            pwm = null,
            pwmObservedAtMs = null,
        )

        val bothFresh = base.copy(
            batteryLevelReported = batteryReading(76u, MobileValueSourceDto.REPORTED),
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(reportedAt),
            batteryLevelEstimated = batteryReading(62u, MobileValueSourceDto.ESTIMATED),
            batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(estimatedAt),
        )
        val selectedReported = bothFresh.horizonBattery(nowMs)
        assertNotNull(selectedReported)
        assertEquals(76u.toUByte(), selectedReported?.percent)
        assertEquals(false, selectedReported?.isEstimated)
        assertEquals(reportedAt, selectedReported?.observedAtMs)
        assertEquals(76u.toUByte(), bothFresh.horizonBatteryReportedInput()?.percent)
        assertEquals(reportedAt, bothFresh.horizonBatteryReportedInput()?.observedAtMs)
        assertEquals(62u.toUByte(), bothFresh.horizonBatteryEstimatedInput()?.percent)
        assertEquals(estimatedAt, bothFresh.horizonBatteryEstimatedInput()?.observedAtMs)

        val staleReported = bothFresh.copy(
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(staleAt),
        )
        val selectedEstimated = staleReported.horizonBattery(nowMs)
        assertNotNull(selectedEstimated)
        assertEquals(62u.toUByte(), selectedEstimated?.percent)
        assertEquals(true, selectedEstimated?.isEstimated)
        assertEquals(estimatedAt, selectedEstimated?.observedAtMs)

        val outOfRangeReported = bothFresh.copy(
            batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs),
        )
        assertEquals(101u.toUByte(), outOfRangeReported.horizonBatteryReportedInput()?.percent)
        val fallbackFromOutOfRange = outOfRangeReported.horizonBattery(nowMs)
        assertEquals(62u.toUByte(), fallbackFromOutOfRange?.percent)
        assertEquals(true, fallbackFromOutOfRange?.isEstimated)
        assertEquals(estimatedAt, fallbackFromOutOfRange?.observedAtMs)

        val noValidFallback = outOfRangeReported.copy(
            batteryLevelEstimated = null,
            batteryLevelEstimatedObservedAtMs = null,
        )
        assertNull(noValidFallback.horizonBattery(nowMs))

        val missingClocks = base.copy(
            batteryLevelReported = batteryReading(88u, MobileValueSourceDto.REPORTED),
            batteryLevelReportedObservedAtMs = null,
            batteryLevelEstimated = batteryReading(54u, MobileValueSourceDto.ESTIMATED),
            batteryLevelEstimatedObservedAtMs = null,
        )
        assertNull(missingClocks.horizonBattery(nowMs))

        val futureClock = base.copy(
            batteryLevelReported = batteryReading(88u, MobileValueSourceDto.REPORTED),
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs + 1uL),
            batteryLevelEstimated = null,
            batteryLevelEstimatedObservedAtMs = null,
        )
        assertNull(futureClock.horizonBattery(nowMs))
    }

    @Test
    fun rideDashboardRendersFallbackEstimateAndRejectsMissingOrOutOfRangeReportedBattery() =
        withRide { activity, ride ->
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val staleAt = nowMs - 2_001uL
            val estimatedAt = nowMs - 400uL

            val staleReportedWithFreshEstimated = verifiedPresentation(
                atMs = nowMs,
                reportedPercent = 91u,
                reportedObservedAtMs = staleAt,
                estimatedPercent = 58u,
                estimatedObservedAtMs = estimatedAt,
            )
            ride.render(staleReportedWithFreshEstimated)
            layoutRide(ride)
            val batteryCard = tagged<View>(ride, "ride.readings.open")
            assertTrue(hasText(batteryCard, "≈58%"))
            assertTrue(hasText(batteryCard, activity.getString(R.string.estimated_battery)))
            assertFalse(hasText(batteryCard, "91%"))

            val outOfRangeOnly = verifiedPresentation(
                atMs = nowMs,
                reportedPercent = 101u,
                reportedObservedAtMs = nowMs,
                estimatedPercent = null,
                estimatedObservedAtMs = null,
            )
            ride.render(outOfRangeOnly)
            layoutRide(ride)
            assertTrue(hasText(batteryCard, activity.getString(R.string.unavailable)))
            assertFalse(hasText(batteryCard, "100%"))

            val missingClockOnly = verifiedPresentation(
                atMs = nowMs,
                reportedPercent = 77u,
                reportedObservedAtMs = null,
                estimatedPercent = null,
                estimatedObservedAtMs = null,
            )
            ride.render(missingClockOnly)
            layoutRide(ride)
            assertTrue(hasText(batteryCard, activity.getString(R.string.unavailable)))
            assertFalse(hasText(batteryCard, "77%"))
        }

    @Test
    fun wearAndGarminAdaptersPreserveRustSelectionSourceAndObservationClock() {
        val nowMs = 20_000uL
        val nowEpochMs = 1_800_000_000_000L
        val estimatedAgeMs = 750uL
        val estimatedAt = nowMs - estimatedAgeMs
        val staleAt = nowMs - 2_001uL

        val fallbackPresentation = verifiedPresentation(
            atMs = nowMs,
            reportedPercent = 90u,
            reportedObservedAtMs = staleAt,
            estimatedPercent = 61u,
            estimatedObservedAtMs = estimatedAt,
        ).withoutSpeedOrPwm()
        val fallbackPresentationFrame = fallbackPresentation.wristFrame(nowMs, nowEpochMs)
        val wearFallback = WearablePhoneBridge.buildRideData(
            frame = fallbackPresentationFrame,
            headroom = null,
            useMetricUnits = false,
        )
        assertTrue(wearFallback.getBoolean("hasBattery"))
        assertEquals(61, wearFallback.getInt("batteryPercent"))
        assertTrue(wearFallback.getBoolean("batteryEstimated"))
        assertFalse(wearFallback.getBoolean("stale"))
        assertEquals(nowEpochMs + 2_000L - estimatedAgeMs.toLong(), wearFallback.getLong("validUntilEpochMs"))

        val garminFallback = GarminConnectIqBridge.buildRideMessage(
            frame = fallbackPresentationFrame,
            headroomPermille = null,
            useMetricUnits = false,
            phoneSession = "session-1",
        )
        assertEquals(true, garminFallback["fresh"])
        assertEquals(61, garminFallback["battery"])
        assertEquals(wearFallback.getLong("validUntilEpochMs"), garminFallback["validUntilEpochMs"])
        assertEquals(true, garminFallback["batteryEstimated"])
        assertEquals(nowEpochMs - estimatedAgeMs.toLong(), garminFallback["publishedAtEpochMs"])

        val invalidPresentation = verifiedPresentation(
            atMs = nowMs,
            reportedPercent = 101u,
            reportedObservedAtMs = nowMs,
            estimatedPercent = 50u,
            estimatedObservedAtMs = null,
        ).withoutSpeedOrPwm()
        val invalidPresentationFrame = invalidPresentation.wristFrame(nowMs, nowEpochMs)
        val wearInvalid = WearablePhoneBridge.buildRideData(
            frame = invalidPresentationFrame,
            headroom = null,
            useMetricUnits = false,
        )
        assertFalse(wearInvalid.getBoolean("hasBattery"))
        assertFalse(wearInvalid.containsKey("batteryPercent"))
        assertFalse(wearInvalid.containsKey("batteryEstimated"))
        assertTrue(wearInvalid.getBoolean("stale"))

        val garminInvalid = GarminConnectIqBridge.buildRideMessage(
            frame = invalidPresentationFrame,
            headroomPermille = null,
            useMetricUnits = false,
            phoneSession = "session-1",
        )
        assertEquals(false, garminInvalid["fresh"])
        assertFalse(garminInvalid.containsKey("battery"))
        assertFalse(garminInvalid.containsKey("batteryEstimated"))

        val reportedAgeMs = 300uL
        val reportedAt = nowMs - reportedAgeMs
        val disconnected = verifiedPresentation(
            atMs = nowMs,
            reportedPercent = 82u,
            reportedObservedAtMs = reportedAt,
            estimatedPercent = 55u,
            estimatedObservedAtMs = estimatedAt,
            readiness = MobileConnectionReadinessDto.DISCONNECTED,
            transport = MobileConnectionTransportStateDto.DISCONNECTED,
        ).withoutSpeedOrPwm()
        val disconnectedFrame = disconnected.wristFrame(nowMs, nowEpochMs)
        val wearDisconnected = WearablePhoneBridge.buildRideData(
            frame = disconnectedFrame,
            headroom = null,
            useMetricUnits = false,
        )
        assertFalse(wearDisconnected.getBoolean("hasBattery"))
        assertFalse(wearDisconnected.containsKey("batteryPercent"))

        val garminDisconnected = GarminConnectIqBridge.buildRideMessage(
            frame = disconnectedFrame,
            headroomPermille = null,
            useMetricUnits = false,
            phoneSession = "session-1",
        )
        assertFalse(garminDisconnected.containsKey("battery"))
    }

    @Test
    fun packBatteryDelegatesPrecedenceEstimatedZeroAndSingleRefreshDeadlineToRust() {
        val nowMs = 10_000uL
        val telemetry = checkNotNull(
            verifiedPresentation(
                atMs = nowMs,
                reportedPercent = 80u,
                reportedObservedAtMs = 8_500uL,
                estimatedPercent = 62u,
                estimatedObservedAtMs = 9_500uL,
            ).telemetry,
        )

        val bmsZero = bmsSnapshot(batteryReading(0u, MobileValueSourceDto.REPORTED))
        val fromBmsZero = resolvePackBattery(bmsZero, telemetry, nowMs)
        assertEquals(0u.toUByte(), fromBmsZero?.percent)
        assertEquals(false, fromBmsZero?.isEstimated)
        assertNull(fromBmsZero?.refreshAtMs)
        assertEquals("0%", fromBmsZero?.displayText())

        val bmsEstimated = bmsSnapshot(batteryReading(42u, MobileValueSourceDto.ESTIMATED))
        val fromBmsEstimated = resolvePackBattery(bmsEstimated, telemetry, nowMs)
        assertEquals("≈42%", fromBmsEstimated?.displayText())
        assertNull(fromBmsEstimated?.refreshAtMs)

        val fromReported = resolvePackBattery(null, telemetry, nowMs)
        assertEquals("80%", fromReported?.displayText())
        assertEquals(10_501uL, fromReported?.refreshAtMs)

        val fromEstimated = resolvePackBattery(null, telemetry, 10_501uL)
        assertEquals("≈62%", fromEstimated?.displayText())
        assertEquals(11_501uL, fromEstimated?.refreshAtMs)

        assertNull(resolvePackBattery(null, telemetry, 11_501uL))

        val futureTelemetry = telemetry.copy(
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs + 1uL),
            batteryLevelEstimated = null,
            batteryLevelEstimatedObservedAtMs = null,
        )
        assertNull(resolvePackBattery(null, futureTelemetry, nowMs))

        val invalidTelemetry = telemetry.copy(
            batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
            batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            batteryLevelEstimated = null,
            batteryLevelEstimatedObservedAtMs = null,
        )
        assertNull(resolvePackBattery(null, invalidTelemetry, nowMs))
    }

    private fun bmsSnapshot(energyPercent: BatteryLevelReading?): MobileBmsSnapshotDto =
        MobileBmsSnapshotDto(
            0u, null, MobileReadbackAvailabilityDto.AVAILABLE,
            MobileBmsTopologyDto("Unknown", null, null, 0u, 0u, MobileBmsTopologyConfidenceDto.UNVERIFIED),
            null, null, null, null,
            energyPercent,
            null, null, null, null, null, null, null, emptyList(),
            null, null, null, null, null, emptyList(), emptyList(), emptyList(), null, null,
        )

    private fun batteryReading(percent: UByte, source: MobileValueSourceDto) = BatteryLevelReading(
        value = BatteryLevel(percent),
        source = source,
        quality = MobileValueQualityDto.KNOWN,
        verification = MobileVerificationStatusDto.HARDWARE_VERIFIED,
    )

    private fun verifiedPresentation(
        atMs: ULong,
        reportedPercent: UByte?,
        reportedObservedAtMs: ULong?,
        estimatedPercent: UByte?,
        estimatedObservedAtMs: ULong?,
        operatingState: RideOperatingState = RideOperatingState.RIDING,
        chargeMode: MobileChargeModeDto = MobileChargeModeDto.UNKNOWN,
        readiness: MobileConnectionReadinessDto = MobileConnectionReadinessDto.VERIFIED,
        transport: MobileConnectionTransportStateDto = MobileConnectionTransportStateDto.CONNECTED,
    ): BlePresentation {
        val base = productionReplayPresentation()
        val session = checkNotNull(base.session)
        val telemetry = checkNotNull(base.telemetry)
        return base.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(
                    readiness = readiness,
                    transport = transport,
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
                atMs = MobileMonotonicMillisDto(atMs),
                operatingState = operatingState,
                chargeMode = MobileChargeModeReadingDto(
                    chargeMode,
                    MobileValueSourceDto.REPORTED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryLevelReported = reportedPercent?.let { batteryReading(it, MobileValueSourceDto.REPORTED) },
                batteryLevelReportedObservedAtMs = reportedObservedAtMs?.let(::MobileMonotonicMillisDto),
                batteryLevelEstimated = estimatedPercent?.let { batteryReading(it, MobileValueSourceDto.ESTIMATED) },
                batteryLevelEstimatedObservedAtMs = estimatedObservedAtMs?.let(::MobileMonotonicMillisDto),
            ),
        )
    }

    private fun BlePresentation.withoutSpeedOrPwm(): BlePresentation = copy(
        telemetry = telemetry?.copy(
            speed = null,
            speedObservedAtMs = null,
            pwm = null,
            pwmObservedAtMs = null,
        ),
    )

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

    private fun hasText(root: View, text: String): Boolean {
        if (root is TextView && root.text?.toString() == text) return true
        if (root is ViewGroup) {
            for (index in 0 until root.childCount) {
                if (hasText(root.getChildAt(index), text)) return true
            }
        }
        return false
    }
}
