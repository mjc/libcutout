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
import uniffi.cutout_mobile_ffi.MobileChargingPriceBasisDto
import uniffi.cutout_mobile_ffi.MobileChargingPriceDraftDto
import uniffi.cutout_mobile_ffi.MobileChargingPriceDto
import uniffi.cutout_mobile_ffi.MobileChargingReconciliation
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingStatusDto
import uniffi.cutout_mobile_ffi.mobileChargingParsePriceDraft

open class ChargingSpotEditorPanelTest {
    @Test
    fun rustPriceDraftAcceptsLocalizedDecimalsAndRejectsBadCurrencyAndBounds() {
        for (amount in listOf("12.34", "12,34")) {
            assertEquals(
                MobileChargingPriceDraftDto.Valid(
                    MobileChargingPriceDto(1_234UL, "EUR", 2u.toUByte(), MobileChargingPriceBasisDto.PER_HOUR),
                ),
                mobileChargingParsePriceDraft(
                    MobileChargingCostDto.PAID, amount, "eur", MobileChargingPriceBasisDto.PER_HOUR,
                ),
            )
        }
        assertEquals(
            MobileChargingPriceDraftDto.Absent,
            mobileChargingParsePriceDraft(MobileChargingCostDto.PAID, " ", "USD", null),
        )
        for ((amount, currency) in listOf(
            "1.00" to "", "1.00" to "US", "1.00" to "US$", "1,234.56" to "USD", "1.234" to "USD",
            "90000000000000.01" to "USD",
        )) {
            assertEquals(
                MobileChargingPriceDraftDto.Invalid,
                mobileChargingParsePriceDraft(
                    MobileChargingCostDto.PAID, amount, currency, MobileChargingPriceBasisDto.PER_HOUR,
                ),
            )
        }
    }

    @Test
    fun staleConflictReadReturnsTheNewerReadback() {
        val reconciliation = MobileChargingReconciliation()
        val staleTicket = reconciliation.beginObservation()
        val newerTicket = reconciliation.beginObservation()
        val newer = MobileChargingSpotDto(
            id = "spot",
            input = null,
            owned = true,
            status = MobileChargingStatusDto.PUBLISHED,
            localRevision = 12UL,
            remoteId = null,
            remoteRevision = 0UL,
            changeSequence = 0UL,
            verifiedAtMs = null,
            vote = null,
            voteRevision = 0UL,
            votesUp = 0UL,
            votesDown = 0UL,
            pendingOperations = 0U,
            pendingVote = false,
        )
        assertEquals(newer, reconciliation.reconcileReadback(newerTicket, newer))
        val stale = MobileChargingSpotDto(
            id = newer.id,
            input = newer.input,
            owned = newer.owned,
            status = newer.status,
            localRevision = 11UL,
            remoteId = newer.remoteId,
            remoteRevision = newer.remoteRevision,
            changeSequence = newer.changeSequence,
            verifiedAtMs = newer.verifiedAtMs,
            vote = newer.vote,
            voteRevision = newer.voteRevision,
            votesUp = newer.votesUp,
            votesDown = newer.votesDown,
            pendingOperations = newer.pendingOperations,
            pendingVote = newer.pendingVote,
        )
        assertEquals(newer, reconciliation.reconcileReadback(staleTicket, stale))

        val withdrawnReconciliation = MobileChargingReconciliation()
        val staleBeforeWithdrawal = withdrawnReconciliation.beginObservation()
        withdrawnReconciliation.recordWithdrawal("spot", 12UL)
        assertEquals(null, withdrawnReconciliation.reconcileReadback(staleBeforeWithdrawal, newer))
    }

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
