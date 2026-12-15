package lol.cutout.local

import android.app.Activity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.TextView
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
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsGroupSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyDto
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
            assertTrue(allTexts.any { it.contains("Waiting for pack data") })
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
