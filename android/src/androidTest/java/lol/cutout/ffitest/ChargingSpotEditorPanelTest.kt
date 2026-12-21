package lol.cutout.ffitest

import android.content.Intent
import android.view.View
import android.widget.EditText
import androidx.test.platform.app.InstrumentationRegistry
import lol.cutout.ChargingSpotEditorPanel
import lol.cutout.MainActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto

open class ChargingSpotEditorPanelTest {
    @Test
    fun emptyAddAndSavedEditKeepTextSelectionAndFocusAcrossValidationAndRestoration() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(
            Intent(instrumentation.targetContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        try {
            instrumentation.runOnMainSync {
                var writes = 0
                val coordinate = MobileMapCoordinateDto(40.0, -105.0)
                val panel = ChargingSpotEditorPanel(activity, null, coordinate, {}, { writes++ })
                try {
                    activity.setContentView(panel)
                    val name = panel.findViewWithTag<EditText>("charging_editor_name")
                    assertEquals("", name.text.toString())
                    assertEquals("", panel.findViewWithTag<EditText>("charging_editor_access_note").text.toString())
                    name.setText("West picnic shelter")
                    name.requestFocus()
                    name.setSelection(5, 11)
                    panel.findViewWithTag<EditText>("charging_editor_latitude").setText("bad latitude")
                    panel.findViewWithTag<View>("charging_editor_save").performClick()
                    assertEquals(0, writes)
                    assertTrue(name.hasFocus())
                    assertEquals(5, name.selectionStart)
                    assertEquals(11, name.selectionEnd)
                    val draft = panel.saveDraftState()
                    val restored = ChargingSpotEditorPanel(activity, null, coordinate, {}, { writes++ })
                    try {
                        activity.setContentView(restored)
                        restored.restoreDraftState(draft)
                        val restoredName = restored.findViewWithTag<EditText>("charging_editor_name")
                        assertEquals("West picnic shelter", restoredName.text.toString())
                        assertTrue(restoredName.hasFocus())
                        assertEquals(5, restoredName.selectionStart)
                        assertEquals(11, restoredName.selectionEnd)
                        assertEquals("bad latitude", restored.findViewWithTag<EditText>("charging_editor_latitude").text.toString())
                        restored.findViewWithTag<View>("charging_editor_cancel").performClick()
                        assertEquals(0, writes)
                    } finally {
                        restored.close()
                    }
                } finally {
                    panel.close()
                }
                val input = MobileChargingInputDto(
                    coordinate, "Beside the fountain", MobileChargingCostDto.FREE,
                    "Creekside plaza", null, "Dawn to dusk", null, null, emptyList(),
                )
                val saved = ChargingSpotEditorPanel(activity, null, coordinate, {}, { writes++ }, initialInput = input)
                try {
                    assertEquals("Creekside plaza", saved.findViewWithTag<EditText>("charging_editor_name").text.toString())
                    assertEquals("Beside the fountain", saved.findViewWithTag<EditText>("charging_editor_access_note").text.toString())
                    assertFalse(saved.findViewWithTag<EditText>("charging_editor_hours").text.isEmpty())
                    assertEquals(0, writes)
                } finally {
                    saved.close()
                }
            }
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }
    }
}
