package lol.cutout.local

import android.app.Activity
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
import java.time.Duration
import lol.cutout.PackPanel
import lol.cutout.R
import lol.cutout.ffitest.PackPanelTest
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsGroupSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.Resistance
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageDelta
import uniffi.cutout_mobile_ffi.VoltageDeltaReading
import uniffi.cutout_mobile_ffi.VoltageReading

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPackPanelTest : PackPanelTest() {
    @Test
    fun unknownTopologyWithNonEmptyGroupsShowsLayoutUnknownAndReturnToRideInsteadOfCellMap() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            var returnedToRide = 0
            val panel = PackPanel(activity) { returnedToRide++ }
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val groups = (1..12).map { idx -> group(idx, 3960 + idx) }
            val unknown = baseSnapshot(groups).copy(
                observedGroupCount = 12u,
                topology = MobileBmsTopologyDto("12 groups", null, null, 1u, 1u, MobileBmsTopologyConfidenceDto.UNVERIFIED),
            )
            panel.render(replay.copy(bms = unknown))

            val allTexts = texts(panel)
            assertTrue(allTexts.contains(activity.getString(R.string.pack_unknown_topology)))
            assertTrue(allTexts.any { it.contains("12 groups reported. The pack layout is unknown, so there’s no cell map.") })
            assertNull(panel.findViewWithTag<View>("pack.group.1"))
            assertNull(panel.findViewWithTag<View>("pack.explore-cell-map"))

            val returnBtn = panel.findViewWithTag<Button>("pack.return-to-ride")
            assertNotNull(returnBtn)
            assertTrue(returnBtn.performClick())
            assertEquals(1, returnedToRide)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun waitingForPackDataRetainsControllerReadingsAndReturnToRideCta() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            var returnedToRide = 0
            val panel = PackPanel(activity) { returnedToRide++ }
            activity.setContentView(panel)
            val replay = productionReplayPresentation().copy(bms = null)
            panel.render(replay)

            val allTexts = texts(panel)
            assertTrue(allTexts.contains(activity.getString(R.string.pack_controller_readings)))
            assertEquals(1, allTexts.count { it == "Waiting for pack data" })
            assertFalse(allTexts.contains(activity.getString(R.string.pack_no_readback)))
            assertTrue(panel.findViewWithTag<Button>("pack.return-to-ride").performClick())
            assertEquals(1, returnedToRide)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun sparseCellMapShowsMissingPositionsAndNonColorMarkersAndDetailPreservesMissingGroup() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val g1 = group(1, 3968)
            val g3 = group(3, 3984)
            val sparse = baseSnapshot(listOf(g1, g3)).copy(
                observedGroupCount = 2u,
                topology = MobileBmsTopologyDto("4S pack", 4u, 1u, 1u, 1u, MobileBmsTopologyConfidenceDto.VERIFIED),
                lowestGroupIndex = 1u,
                highestGroupIndex = 3u,
                cellDelta = VoltageDeltaReading(
                    VoltageDelta(16),
                    MobileValueSourceDto.CALCULATED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.SOURCE_VERIFIED,
                ),
            )
            panel.render(replay.copy(bms = sparse))

            assertEquals("78%", panel.findViewWithTag<TextView>("pack.overview.energy").text.toString())
            assertEquals("16 mV", panel.findViewWithTag<TextView>("pack.overview.spread").text.toString())
            assertTrue(panel.findViewWithTag<Button>("pack.explore-cell-map").performClick())

            val cell1 = panel.findViewWithTag<View>("pack.group.1")
            val missing2 = panel.findViewWithTag<View>("pack.group.missing.2")
            val cell3 = panel.findViewWithTag<View>("pack.group.3")
            val missing4 = panel.findViewWithTag<View>("pack.group.missing.4")
            assertNotNull(cell1)
            assertNotNull(missing2)
            assertNotNull(cell3)
            assertNotNull(missing4)
            assertTrue(checkNotNull(cell1.contentDescription).contains("lowest", ignoreCase = true))
            assertTrue(checkNotNull(cell3.contentDescription).contains("highest", ignoreCase = true))
            assertTrue(checkNotNull(missing2.contentDescription).contains(activity.getString(R.string.unavailable)))
            assertFalse(missing2.isEnabled)
            assertTrue(texts(missing2).any { it.contains("?") })

            assertTrue(cell3.performClick())
            assertEquals("+16 mV", panel.findViewWithTag<TextView>("pack.detail.above-lowest").text.toString())
            assertEquals("16 mV", panel.findViewWithTag<TextView>("pack.detail.spread").text.toString())
            assertNotNull(panel.findViewWithTag<Button>("pack.detail.see-all"))

            // When the inspected group disappears in a subsequent readback, Detail stays in an explicit unavailable state.
            val without3 = sparse.copy(groups = listOf(g1), observedGroupCount = 1u, highestGroupIndex = 1u)
            panel.render(replay.copy(bms = without3))
            assertNotNull(panel.findViewWithTag<View>("pack.detail.unavailable"))
            assertTrue(texts(panel).any { it.contains("Group 3 is no longer reported") })

            assertTrue(panel.handleBack())
            assertTrue(panel.handleBack())
            assertNotNull(panel.findViewWithTag<View>("pack.explore-cell-map"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun emptyAvailableReadbackRetainsControllerMeasurementsWithoutPercentageOrGrid() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            panel.render(productionReplayPresentation().copy(bms = baseSnapshot(emptyList()).copy(
                energyPercent = null, voltage = null,
            )))
            assertTrue(texts(panel).any { it == "Waiting for pack data" })
            assertNotNull(panel.findViewWithTag<View>("pack.metric.${activity.getString(R.string.voltage)}"))
            assertNull(panel.findViewWithTag<View>("pack.overview.energy"))
            assertNull(panel.findViewWithTag<View>("pack.explore-cell-map"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun absentBatteryPercentageHidesHeroAndBarAndCellMarkersRemainVisibleWithoutColor() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val snapshot = baseSnapshot(listOf(group(1, 3968))).copy(energyPercent = null)
            panel.render(replay.copy(bms = snapshot, telemetry = null))
            assertEquals(View.GONE, panel.findViewWithTag<View>("pack.overview.energy").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("pack.overview.segmented-bar").visibility)
            panel.findViewWithTag<View>("pack.explore-cell-map").performClick()
            val cell = panel.findViewWithTag<View>("pack.group.1")
            assertTrue(texts(cell).any { it.contains("↓") && it.contains("↑") })
            assertTrue(cell.contentDescription.toString().contains("Group 1"))
            assertTrue(cell.contentDescription.toString().contains("3.968 V"))
            assertTrue(cell.contentDescription.toString().contains("lowest"))
            assertTrue(cell.contentDescription.toString().contains("highest"))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun cellDetailNextAndSeeAllRestoreGridPositionAndRecoveryValuesStayLive() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val snapshot = baseSnapshot((1..80).map { group(it, 3960 + it) })
            panel.render(replay.copy(bms = snapshot))
            panel.findViewWithTag<View>("pack.explore-cell-map").performClick()
            val width = activity.resources.displayMetrics.density.times(393).toInt()
            val height = activity.resources.displayMetrics.density.times(400).toInt()
            fun layout() {
                panel.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
                panel.layout(0, 0, width, height)
                shadowOf(activity.mainLooper).idle()
            }
            layout()
            panel.scrollTo(0, 160)
            val expectedScroll = panel.scrollY
            assertTrue(expectedScroll > 0)
            panel.findViewWithTag<View>("pack.group.50").performClick()
            panel.findViewWithTag<View>("pack.detail.next").performClick()
            assertTrue(texts(panel).contains("Group 51"))
            panel.findViewWithTag<View>("pack.detail.see-all").performClick()
            layout()
            assertEquals(expectedScroll, panel.scrollY)

            val empty = snapshot.copy(groups = emptyList())
            panel.render(replay.copy(bms = empty))
            val voltageTag = "pack.metric.${activity.getString(R.string.voltage)}"
            val voltage = panel.findViewWithTag<TextView>(voltageTag)
            panel.render(replay.copy(bms = empty.copy(voltage = empty.voltage?.copy(value = Voltage(160_000)))))
            assertTrue(panel.findViewWithTag<TextView>(voltageTag) === voltage)
            assertEquals("160.0 V", voltage.text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun controllerFallbackPreservesEstimatedZeroAndRefreshesOnClockOnlyExpiry() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val baseTelemetry = checkNotNull(replay.telemetry)
            fun batteryReading(percent: UByte, source: MobileValueSourceDto) = BatteryLevelReading(
                BatteryLevel(percent), source, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )

            // Recovery view (bms = null): stale reported falls back to fresh estimated, then expires on clock only.
            val staleReportedWithEstimated = replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(nowMs),
                    batteryLevelReported = batteryReading(91u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs - 2_001uL),
                    batteryLevelEstimated = batteryReading(58u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(nowMs - 500uL),
                ),
            )
            panel.render(staleReportedWithEstimated)
            assertEquals("≈58%", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            shadowOf(activity.mainLooper).idleFor(Duration.ofMillis(1_501))
            assertEquals("—", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            // Zero reported beats fresh estimated; zero estimated shows ≈0%; future/invalid are rejected.
            val zeroClock = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            panel.render(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelReported = batteryReading(0u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelEstimated = batteryReading(50u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(zeroClock),
                ),
            ))
            assertEquals("0%", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            panel.render(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelEstimated = batteryReading(0u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(zeroClock),
                ),
            ))
            assertEquals("≈0%", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            panel.render(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelReported = batteryReading(88u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(zeroClock + 10_000uL),
                    batteryLevelEstimated = null,
                    batteryLevelEstimatedObservedAtMs = null,
                ),
            ))
            assertEquals("—", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            panel.render(replay.copy(
                bms = null,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelReported = batteryReading(101u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelEstimated = null,
                    batteryLevelEstimatedObservedAtMs = null,
                ),
            ))
            assertEquals("—", panel.findViewWithTag<TextView>("pack.metric.battery").text.toString())

            // Overview (bms present without energyPercent): transitions reported -> ≈estimated -> hidden on clock only.
            val overviewNoEnergy = baseSnapshot(listOf(group(1, 3968))).copy(energyPercent = null)
            panel.render(replay.copy(
                bms = overviewNoEnergy,
                telemetry = baseTelemetry.copy(
                    atMs = MobileMonotonicMillisDto(zeroClock),
                    batteryLevelReported = batteryReading(80u, MobileValueSourceDto.REPORTED),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(zeroClock - 1_500uL),
                    batteryLevelEstimated = batteryReading(62u, MobileValueSourceDto.ESTIMATED),
                    batteryLevelEstimatedObservedAtMs = MobileMonotonicMillisDto(zeroClock - 500uL),
                ),
            ))
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("pack.overview.energy").visibility)
            assertEquals("80%", panel.findViewWithTag<TextView>("pack.overview.energy").text.toString())
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("pack.overview.segmented-bar").visibility)

            shadowOf(activity.mainLooper).idleFor(Duration.ofMillis(501))
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("pack.overview.energy").visibility)
            assertEquals("≈62%", panel.findViewWithTag<TextView>("pack.overview.energy").text.toString())

            shadowOf(activity.mainLooper).idleFor(Duration.ofMillis(1_000))
            assertEquals(View.GONE, panel.findViewWithTag<View>("pack.overview.energy").visibility)
            assertEquals(View.GONE, panel.findViewWithTag<View>("pack.overview.segmented-bar").visibility)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun bmsEnergyPercentTakesPrecedenceOverControllerFallbackIncludingZeroAndEstimated() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        try {
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val panel = PackPanel(activity)
            activity.setContentView(panel)
            val replay = productionReplayPresentation()
            val freshController = checkNotNull(replay.telemetry).copy(
                atMs = MobileMonotonicMillisDto(nowMs),
                batteryLevelReported = BatteryLevelReading(
                    BatteryLevel(85u), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(nowMs),
            )
            val bmsZero = baseSnapshot(listOf(group(1, 3968))).copy(
                energyPercent = BatteryLevelReading(
                    BatteryLevel(0u), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED,
                ),
            )
            panel.render(replay.copy(bms = bmsZero, telemetry = freshController))
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("pack.overview.energy").visibility)
            assertEquals("0%", panel.findViewWithTag<TextView>("pack.overview.energy").text.toString())
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("pack.overview.segmented-bar").visibility)

            val bmsEstimated = bmsZero.copy(
                energyPercent = BatteryLevelReading(
                    BatteryLevel(42u), MobileValueSourceDto.ESTIMATED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED,
                ),
            )
            panel.render(replay.copy(bms = bmsEstimated, telemetry = freshController))
            assertEquals("≈42%", panel.findViewWithTag<TextView>("pack.overview.energy").text.toString())
            val batteryTag = "pack.metric.${activity.getString(R.string.battery)}"
            assertEquals("≈42%", panel.findViewWithTag<TextView>(batteryTag).text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun group(index: Int, mv: Int): MobileBmsGroupSnapshotDto {
        val reading = VoltageReading(
            Voltage(mv),
            MobileValueSourceDto.REPORTED,
            MobileValueQualityDto.KNOWN,
            MobileVerificationStatusDto.SOURCE_VERIFIED,
        )
        return MobileBmsGroupSnapshotDto(
            index.toUShort(), 1u, index.toUShort(), null, reading, Voltage(mv),
            listOf(Voltage(mv - 4), Voltage(mv)), listOf(1uL, 2uL), null, Resistance(12u),
            false, MobileBmsAlertLevelDto.NOMINAL, null,
        )
    }

    private fun baseSnapshot(groups: List<MobileBmsGroupSnapshotDto>): MobileBmsSnapshotDto =
        MobileBmsSnapshotDto(
            groups.size.toUInt(),
            groups.maxByOrNull { it.voltage?.value?.value ?: 0 }?.index,
            MobileReadbackAvailabilityDto.AVAILABLE,
            MobileBmsTopologyDto("Verified pack", groups.size.toUShort(), 1u, 1u, 1u, MobileBmsTopologyConfidenceDto.VERIFIED),
            null, null, null, null,
            BatteryLevelReading(BatteryLevel(78u), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED),
            VoltageReading(Voltage(159_000), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED),
            null, null, null,
            VoltageDeltaReading(VoltageDelta(16), MobileValueSourceDto.CALCULATED, MobileValueQualityDto.KNOWN, MobileVerificationStatusDto.SOURCE_VERIFIED),
            groups.minByOrNull { it.voltage?.value?.value ?: Int.MAX_VALUE }?.index,
            null, emptyList(), null, null, null, null, null,
            groups, emptyList(), emptyList(), null, null,
        )

    private fun texts(root: View): List<String> =
        descendants(root).filterIsInstance<TextView>().map { it.text.toString() }.toList()

    private fun descendants(root: View): Sequence<View> = sequence {
        yield(root)
        if (root is ViewGroup) for (i in 0 until root.childCount) yieldAll(descendants(root.getChildAt(i)))
    }
}
