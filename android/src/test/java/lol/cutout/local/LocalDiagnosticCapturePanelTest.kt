package lol.cutout.local

import android.app.Activity
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ImageView
import android.widget.TextView
import lol.cutout.CutoutApplication
import lol.cutout.CutoutIcon
import lol.cutout.DiagnosticCapturePanel
import lol.cutout.HorizonTokens
import lol.cutout.NearbyPev
import lol.cutout.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileCaptureIntegrityDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionCategoriesDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionLocalPayloadStateDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionOriginDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionPhaseDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionReceiptDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionSourceDto
import uniffi.cutout_mobile_ffi.MobileCaptureSubmissionStatusDto
import uniffi.cutout_mobile_ffi.MobileCaptureHistorySubmissionDto
import uniffi.cutout_mobile_ffi.MobileLiveCaptureHistoryEntryDto
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-night-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalDiagnosticCapturePanelTest {
    @Test
    fun interruptedHistoryKeepsPrivateReviewActionAndSentBadgeHasGreenIconAndText() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val panel = DiagnosticCapturePanel(
            activity,
            (activity.application as CutoutApplication).bluetooth,
            {},
            charging = (activity.application as CutoutApplication).charging,
        )
        val receipt = MobileCaptureSubmissionReceiptDto(
            operationId = "fixed-operation",
            sha256 = "a".repeat(64),
            bytes = 100uL,
            receivedAtMilliseconds = 1_700_000_000_000uL,
        )
        val status = MobileCaptureSubmissionStatusDto(
            operationId = "fixed-operation",
            phase = MobileCaptureSubmissionPhaseDto.SENT,
            origin = MobileCaptureSubmissionOriginDto.UNKNOWN,
            integrity = MobileCaptureIntegrityDto.Unknown,
            localPayloadState = MobileCaptureSubmissionLocalPayloadStateDto.RETAINED,
            categories = MobileCaptureSubmissionCategoriesDto(
                deviceIdentifiers = true,
                location = false,
                notes = false,
                annotations = false,
                settingsObservations = false,
            ),
            droppedMessages = 0uL,
            byteCount = 100uL,
            receipt = receipt,
            failure = null,
        )
        val entry = MobileLiveCaptureHistoryEntryDto(
            liveCaptureId = "interrupted-id",
            interrupted = true,
            integrity = MobileCaptureIntegrityDto.Unknown,
            recording = null,
            platformIdentifier = "wheel",
            startedAtMilliseconds = 100uL,
            finishedAtMilliseconds = 200uL,
            eventCount = 1uL,
            storedBytes = 100uL,
            submission = MobileCaptureHistorySubmissionDto(
                source = MobileCaptureSubmissionSourceDto.LiveCapture("interrupted-id"),
                sourceArtifactId = "interrupted-id",
                status = status,
            ),
        )

        try {
            val row = panel.historyRow(entry)
            assertEquals(activity.getString(R.string.capture_untitled),
                findText(row, activity.getString(R.string.capture_untitled)).text)

            val review = checkNotNull(row.findViewWithTag<View>("captures.history.interrupted-id.notes"))
            assertTrue(review.isEnabled)
            assertEquals(activity.getString(R.string.capture_review_private_send), (review as android.widget.Button).text)
            val interrupted = findText(row, activity.getString(R.string.capture_interrupted))
            assertEquals(HorizonTokens.AMBER, interrupted.currentTextColor)
            val sent = checkNotNull(row.findViewWithTag<TextView>("captures.history.interrupted-id.sent"))
            assertEquals(activity.getString(R.string.capture_sent_privately), sent.text)
            assertEquals(HorizonTokens.MINT, sent.currentTextColor)
            val icon = checkNotNull(row.findViewWithTag<ImageView>("captures.history.interrupted-id.sent.icon"))
            assertTrue(icon.drawable is CutoutIcon)
            assertEquals(activity.getString(R.string.capture_sent_privately), icon.contentDescription)
        } finally {
            panel.dispose()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun manualCaptureRequestsBluetoothThroughTheHostPermissionAction() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val bluetooth = (activity.application as CutoutApplication).bluetooth
        var requests = 0
        val panel = DiagnosticCapturePanel(activity, bluetooth, {}, { requests++ })
        activity.setContentView(panel)
        val ready = CountDownLatch(1)
        val observer = bluetooth.diagnostics.observe { if (it.ready && !it.loading) ready.countDown() }
        try {
            assertTrue(awaitWithMainLooper(ready, 15, TimeUnit.SECONDS))
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(200))
            val start = checkNotNull(panel.findViewWithTag<View>("captures.manual.start"))
            assertTrue(start.isEnabled)
            assertTrue(start.performClick())
            assertEquals(1, requests)
            NativeSurfaceCapture.save(panel, "captures-dark")
        } finally {
            observer.close()
            panel.dispose()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun newCaptureWorksheetPreservesTypedNotesAndObservationsWhenStartFails() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val bluetooth = (activity.application as CutoutApplication).bluetooth
        val panel = DiagnosticCapturePanel(activity, bluetooth, {})
        activity.setContentView(panel)
        try {
            panel.openNewCaptureWorksheet(NearbyPev("AA:BB:CC:DD:EE:FF", "NOSFET Aero", -55, false, null, "NOSFET Aero"))
            assertNotNull(panel.findViewWithTag<View>("captures.worksheet"))
            val noteInput = checkNotNull(panel.findViewWithTag<EditText>("captures.worksheet.note"))
            noteInput.setText("Pedal dip observed at 18 mph")

            checkNotNull(panel.findViewWithTag<View>("captures.worksheet.record_settings")).performClick()
            val settingsNotes = checkNotNull(panel.findViewWithTag<EditText>("captures.settings.notes"))
            settingsNotes.setText("Keep note on validation failure")
            assertFalse(panel.saveSettingsObservation())
            assertNotNull(panel.findViewWithTag<View>("captures.settings.error"))
            assertEquals(
                "Keep note on validation failure",
                panel.findViewWithTag<EditText>("captures.settings.notes")?.text?.toString(),
            )

            checkNotNull(panel.findViewWithTag<EditText>("captures.settings.value")).setText("Medium")
            assertTrue(panel.saveSettingsObservation())
            assertNotNull(panel.findViewWithTag<View>("captures.worksheet"))
            assertEquals(
                "Pedal dip observed at 18 mph",
                panel.findViewWithTag<EditText>("captures.worksheet.note")?.text?.toString(),
            )

            panel.startWorksheetCapture()
            assertNotNull(panel.findViewWithTag<View>("captures.worksheet.error"))
            assertEquals(
                "Pedal dip observed at 18 mph",
                panel.findViewWithTag<EditText>("captures.worksheet.note")?.text?.toString(),
            )
        } finally {
            panel.dispose()
            host.pause().stop().destroy()
        }
    }

    private fun findText(root: View, value: String): TextView {
        if (root is TextView && root.text.toString() == value) return root
        if (root is ViewGroup) {
            for (index in 0 until root.childCount) {
                runCatching { findText(root.getChildAt(index), value) }.getOrNull()?.let { return it }
            }
        }
        error("Text '$value' not found")
    }
}
